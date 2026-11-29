import Foundation
import RafuCore
import Testing

@testable import RafuApp

private let start = Date(timeIntervalSince1970: 50_000)
private let shellPID: Int32 = 7_100
/// The `agy` process (the nearest `agy` ancestor of the helper).
private let agentPID: Int32 = 8_000

/// The captured `agy` 1.5.20 command dialog (see
/// `AntigravityPermissionDialogTests`) for `command`.
private func screen(_ command: String, prefix: String? = nil) -> [String] {
    let prefix = prefix ?? String(command.split(separator: " ").first ?? "")
    return [
        "Command",
        "────────────────────────",
        "Requesting permission for:",
        "  \(command)",
        "Run this command?",
        "> 1. Yes, run command",
        "  2. Yes, and always allow in this conversation for commands that start with '\(prefix)'",
        "  3. Yes, and always allow for commands that start with '\(prefix)' (Persist to settings.json)",
        "  4. No, cancel",
        "",
        "  ↑/↓ Navigate · tab Amend · ctrl+g edit/expand command",
        "  esc to cancel",
        "",
    ]
}

/// An answer-mode `PreToolUse` as the helper writes it, with the process
/// chain through the terminal's shell.
private func preToolUse(
    _ command: String, session: String = "c1", at seconds: TimeInterval = 1,
    chain: [Int32] = [9_000, agentPID, shellPID, 1], agent: Int32? = agentPID
) -> AgentHookEvent {
    AgentHookEvent(
        provider: .agy, sessionID: session, hookEventName: "PreToolUse", cwd: "/repo",
        toolName: "run_command", ancestorProcessIDs: chain, agentProcessID: agent,
        time: start.addingTimeInterval(seconds),
        requestSummary: AgentPermissionRequestSummary.classifyAntigravity(
            toolName: "run_command", arguments: ["CommandLine": command]))
}

private func approve(_ command: String) -> AntigravityTerminalStatus {
    AntigravityTerminalStatus(
        state: .blocked, kind: .permission, message: "Approve Bash: \(command)")
}

@MainActor
private final class Harness {
    let root: URL
    let channel: AgentAnswerChannel
    let requests = AgentRequestStore()
    let terminalID = UUID()
    var runsAntigravity = true
    var processID: Int32? = shellPID
    var status: AntigravityStatusSnapshot?
    var lines: [String]? = nil
    var digits: [Int] = []
    var refusesDigit = false
    var alive: Set<Int32> = [agentPID]
    var scheduled: [(Duration, @MainActor () -> Void)] = []
    var coordinator: AntigravityRequestCoordinator!

    init() {
        root = FileManager.default.temporaryDirectory
            .appending(path: "rafu-agy-answers-\(UUID().uuidString)", directoryHint: .isDirectory)
        channel = AgentAnswerChannel(
            directory: AgentTrackingPaths.antigravityAnswersDirectory(
                forSpool: root.appending(path: "AgentTracking/spool", directoryHint: .isDirectory)))
        coordinator = AntigravityRequestCoordinator(
            channel: channel, requests: requests,
            terminals: { [unowned self] in
                [
                    AntigravityRequestCoordinator.Terminal(
                        candidate: AgentTerminalCandidate(
                            id: terminalID, processID: processID, cwd: "/repo", provider: .agy),
                        runsAntigravity: runsAntigravity, status: status,
                        readScreen: { [unowned self] in lines },
                        sendDigit: { [unowned self] digit in
                            guard !refusesDigit else { return false }
                            digits.append(digit)
                            return true
                        })
                ]
            },
            isProcessAlive: { [unowned self] in alive.contains($0) },
            schedule: { [unowned self] delay, work in scheduled.append((delay, work)) })
    }

    func tearDown() {
        coordinator.stop()
        try? FileManager.default.removeItem(at: root)
    }

    /// One status report, as the terminal accepts it.
    func report(_ value: AntigravityTerminalStatus, at seconds: TimeInterval = 2) {
        status = AntigravityStatusSnapshot(
            status: value, sequence: (status?.sequence ?? 0) + 1,
            receivedAt: start.addingTimeInterval(seconds))
        coordinator.statusChanged(controllerID: terminalID)
    }

    /// Runs every scheduled look whose delay is below `limit`.
    func runScheduled(below limit: Duration = .seconds(1)) {
        let due = scheduled.filter { $0.0 < limit }
        scheduled.removeAll { $0.0 < limit }
        for (_, work) in due { work() }
    }

    func runWatchdog() {
        let due = scheduled.filter { $0.0 == AntigravityRequestCoordinator.watchdogDelay }
        scheduled.removeAll { $0.0 == AntigravityRequestCoordinator.watchdogDelay }
        for (_, work) in due { work() }
    }

    var current: CanvasAgentRequest? { requests.current(for: terminalID) }

    /// Opens an answerable request for `command` the usual way: hook event,
    /// then the status, then the drawn dialog.
    func openAnswerable(_ command: String = "mkdir capture-dir") {
        coordinator.setWatching(true)
        coordinator.handle([preToolUse(command)])
        lines = screen(command)
        report(approve(command))
        runScheduled()
    }

    func choose(_ decision: CanvasAgentRequestDecision) {
        guard let key = current?.key else { return }
        _ = requests.choose(controllerID: terminalID, key: key, decision: decision)
        coordinator.reconcile()
    }
}

@MainActor
@Suite("Antigravity request coordinator")
struct AntigravityRequestCoordinatorTests {
    @Test("All three agree: Allow and Deny only, and accept types exactly one 1")
    func acceptTypesOne() throws {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        let request = try #require(harness.current)
        #expect(request.kind == .command)
        #expect(request.command == "mkdir capture-dir")
        #expect(!request.terminalOnly)
        #expect(request.options.map(\.label) == ["Run", "Deny"])
        // The conversation row is modelled, but the policy hides it; the
        // persist row is never a choice.
        #expect(request.persistChoices.map(\.kind) == [.session])
        #expect(!request.options.contains { $0.decision == .acceptAndRemember(.session) })
        #expect(!request.permits(.cancel))
        harness.choose(.accept)
        #expect(harness.digits == [1])
        #expect(harness.current == nil)
    }

    @Test("The brief message: hook and screen agree, so accept types one 1")
    func briefMessageAccept() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.coordinator.setWatching(true)
        harness.coordinator.handle([preToolUse("mkdir capture-dir")])
        harness.lines = screen("mkdir capture-dir")
        harness.report(
            AntigravityTerminalStatus(state: .blocked, kind: .permission, message: "Approve Bash"))
        harness.runScheduled()
        #expect(harness.current?.kind == .command)
        #expect(harness.current?.command == "mkdir capture-dir")
        harness.choose(.accept)
        #expect(harness.digits == [1])
    }

    @Test("The brief message with another command on screen: a notice, no key")
    func briefMessageScreenDisagrees() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.coordinator.setWatching(true)
        harness.coordinator.handle([preToolUse("mkdir a")])
        harness.lines = screen("mkdir b")
        harness.report(
            AntigravityTerminalStatus(state: .blocked, kind: .permission, message: "Approve Bash"))
        harness.runScheduled()
        #expect(harness.current?.kind == .notice)
        #expect(harness.digits.isEmpty)
    }

    @Test("Deny types the No digit")
    func declineTypesFour() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        harness.choose(.decline)
        #expect(harness.digits == [4])
    }

    @Test("The status changed before the answer: no key")
    func statusChanged() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        let key = harness.current?.key
        // A new report of the same question (a new sequence) closes the row.
        harness.report(approve("mkdir capture-dir"), at: 3)
        #expect(harness.current?.key != key)
        if let key {
            _ = harness.requests.choose(
                controllerID: harness.terminalID, key: key, decision: .accept)
        }
        harness.coordinator.reconcile()
        #expect(harness.digits.isEmpty)
    }

    @Test("The screen changed before the answer: no key, and the row says so")
    func screenChanged() throws {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        harness.lines = ["> ", "", "accept-edits · Gemini 4 Neon · high"]
        harness.choose(.accept)
        #expect(harness.digits.isEmpty)
        let notice = try #require(harness.current)
        #expect(notice.kind == .notice)
        #expect(notice.text == "Could not answer. Open the terminal.")
        #expect(notice.options.isEmpty)
    }

    @Test("A newer hook event before the answer: no key")
    func newerEvent() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        harness.coordinator.handle([preToolUse("mkdir capture-dir", at: 1.5)])
        harness.choose(.accept)
        #expect(harness.digits.isEmpty)
        #expect(harness.current?.text == "Could not answer. Open the terminal.")
    }

    @Test("The agy process that asked is gone: no key at the shell prompt")
    func agentProcessGone() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        harness.alive = []
        harness.choose(.accept)
        #expect(harness.digits.isEmpty)
        #expect(harness.current?.text == "Could not answer. Open the terminal.")
    }

    @Test("An event with no agent process id is never answered by a key")
    func noAgentProcessID() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.coordinator.setWatching(true)
        harness.coordinator.handle([preToolUse("echo hi", agent: nil)])
        harness.lines = screen("echo hi")
        harness.report(approve("echo hi"))
        harness.runScheduled()
        harness.choose(.accept)
        #expect(harness.digits.isEmpty)
    }

    @Test("Agy is no longer the terminal's agent: no key")
    func agentGone() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        harness.runsAntigravity = false
        harness.choose(.accept)
        #expect(harness.digits.isEmpty)
    }

    @Test("The message and the hook disagree: a notice only")
    func messageDisagrees() throws {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.coordinator.setWatching(true)
        harness.coordinator.handle([preToolUse("mkdir a")])
        harness.lines = screen("mkdir b")
        harness.report(approve("mkdir b"))
        harness.runScheduled()
        let notice = try #require(harness.current)
        #expect(notice.kind == .notice)
        #expect(notice.reason == "Permission request")
        #expect(notice.text == "Approve Bash: mkdir b")
        #expect(notice.options.isEmpty)
    }

    @Test("The dialog is drawn after the status: the notice becomes answerable")
    func lateDialog() throws {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.coordinator.setWatching(true)
        harness.coordinator.handle([preToolUse("echo hi")])
        harness.report(approve("echo hi"))
        harness.runScheduled()
        #expect(harness.current?.kind == .notice)
        harness.lines = screen("echo hi")
        harness.runScheduled()
        let request = try #require(harness.current)
        #expect(request.kind == .command)
        #expect(harness.requests.requests(for: harness.terminalID).count == 1)
    }

    @Test("The hook event drains after the status: the notice becomes answerable")
    func lateEvent() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.coordinator.setWatching(true)
        harness.lines = screen("echo hi")
        harness.report(approve("echo hi"))
        harness.runScheduled()
        #expect(harness.current?.kind == .notice)
        harness.coordinator.handle([preToolUse("echo hi")])
        #expect(harness.current?.kind == .command)
    }

    @Test("An event from before the last question ended never matches")
    func staleEvent() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.coordinator.setWatching(true)
        harness.coordinator.handle([preToolUse("ls", at: 1)])
        harness.report(.init(state: .working), at: 5)
        harness.lines = screen("ls")
        harness.report(approve("ls"), at: 6)
        harness.runScheduled()
        #expect(harness.current?.kind == .notice)
    }

    @Test("The watchdog: the same question 2 s after the key opens one notice")
    func watchdog() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        harness.choose(.accept)
        #expect(harness.digits == [1])
        #expect(harness.current == nil)
        harness.runWatchdog()
        #expect(harness.current?.text == "Could not answer. Open the terminal.")
        // There is no second key.
        #expect(harness.digits == [1])
    }

    @Test("The watchdog stays quiet when agy took the answer")
    func watchdogQuiet() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        harness.choose(.accept)
        harness.report(.init(state: .working), at: 3)
        harness.runWatchdog()
        #expect(harness.current == nil)
    }

    @Test("The terminal refuses the digit: the row says so")
    func refusedDigit() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        harness.refusesDigit = true
        harness.choose(.accept)
        #expect(harness.current?.text == "Could not answer. Open the terminal.")
    }

    @Test("The switch off: no request, and turning it off closes the open one")
    func switchOff() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.coordinator.handle([preToolUse("echo hi")])
        harness.lines = screen("echo hi")
        harness.report(approve("echo hi"))
        harness.runScheduled()
        #expect(harness.current == nil)
        harness.coordinator.setWatching(true)
        #expect(harness.current?.kind == .command)
        harness.coordinator.setWatching(false)
        #expect(harness.current == nil)
        #expect(!harness.channel.isWatched)
    }

    @Test("The watch lock is held only while watching")
    func watchLock() {
        let harness = Harness()
        defer { harness.tearDown() }
        #expect(!harness.channel.isWatched)
        harness.coordinator.setWatching(true)
        #expect(harness.channel.isWatched)
        harness.coordinator.setWatching(false)
        #expect(!harness.channel.isWatched)
    }

    @Test("A session matched by folder only (no process chain) gives no request")
    func folderOnly() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.coordinator.setWatching(true)
        harness.coordinator.handle([preToolUse("echo hi", chain: [])])
        harness.lines = screen("echo hi")
        harness.report(approve("echo hi"))
        harness.runScheduled()
        #expect(harness.current?.kind == .notice)
    }

    @Test("The question ends: the row closes")
    func questionEnds() {
        let harness = Harness()
        defer { harness.tearDown() }
        harness.openAnswerable()
        harness.report(.init(state: .working), at: 3)
        #expect(harness.current == nil)
    }

    @Test("A turn boundary of the session drops its pending tool event")
    func boundary() {
        var book = AntigravityRequestBook()
        book.record(preToolUse("echo hi", at: 1))
        let candidate = AgentTerminalCandidate(
            id: UUID(), processID: shellPID, cwd: "/repo", provider: .agy)
        #expect(book.newestEvent(for: candidate) != nil)
        book.record(
            AgentHookEvent(
                provider: .agy, sessionID: "c1", hookEventName: "Stop",
                time: start.addingTimeInterval(2)))
        #expect(book.newestEvent(for: candidate) == nil)
    }

    @Test("Setup: the Antigravity answer hook and switch are separate from Claude Code's")
    func setupModelRecords() throws {
        let suite = TestDefaultsSuite.name("dev.rafu.tests.agy-answers-setup")
        defer { TestDefaultsSuite.remove(suite) }
        let root = FileManager.default.temporaryDirectory
            .appending(path: "rafu-agy-answer-setup-\(UUID().uuidString)/AgentTracking")
        defer { try? FileManager.default.removeItem(at: root.deletingLastPathComponent()) }
        let paths = AgentTrackingPaths(root: root)
        let store = AgentActivityStore(
            paths: paths, defaults: UserDefaults(suiteName: suite) ?? .standard,
            agentRequests: AgentRequestStore(), terminals: { [] }, antigravityTerminals: { [] })
        defer { store.stopAnswering() }
        let model = AgentHookSetupModel(
            store: store, home: root, environment: [:], bundledHelper: nil)
        // Never the real ~/.gemini: the file sits below the temporary root.
        let destination = root.appending(path: "hooks.json")
        #expect(!model.canConnectAnswers(for: .agy))
        let activity = try AgentHookConfiguration.plan(
            provider: .agy, destination: destination, existing: nil, helper: paths.helper,
            spool: paths.spool, removing: false, identity: .lightning)
        model.record(activity)
        #expect(model.canConnectAnswers(for: .agy))
        #expect(!model.canConnectAnswers(for: .claude))
        let answers = try AgentHookConfiguration.plan(
            provider: .agy, destination: destination, existing: activity.after,
            helper: paths.helper, spool: paths.spool, removing: false, scope: .answers,
            identity: .lightning)
        #expect(answers.preview.contains(AgentHookConfiguration.answerFlag))
        model.record(answers)
        #expect(model.answerStatus(for: .agy) == .connected)
        #expect(store.antigravityAnswersConnected)
        #expect(!store.claudeAnswersConnected)
        model.setAnswersEnabled(true, for: .agy)
        #expect(store.antigravityAnswersEnabled)
        #expect(!store.claudeAnswersEnabled)
        // The activity Disconnect also removes the answer hook.
        let disconnect = try AgentHookConfiguration.plan(
            provider: .agy, destination: destination, existing: answers.after,
            helper: paths.helper, spool: paths.spool, removing: true, identity: .lightning)
        model.record(disconnect)
        #expect(model.answerStatus(for: .agy) == .notConnected)
        #expect(!store.antigravityAnswersConnected)
    }

    @Test("Only allow and deny map to a row; a lasting rule never does")
    func rowForDecision() throws {
        let read = try #require(AntigravityPermissionDialog.read(screen("echo hi")))
        let match = try #require(
            AntigravityPermissionMatch.match(
                status: approve("echo hi"), event: preToolUse("echo hi"), dialog: read))
        #expect(AntigravityRequestCoordinator.row(for: .accept, in: match)?.number == 1)
        #expect(AntigravityRequestCoordinator.row(for: .decline, in: match)?.number == 4)
        #expect(AntigravityRequestCoordinator.row(for: .cancel, in: match) == nil)
        #expect(
            AntigravityRequestCoordinator.row(for: .acceptAndRemember(.session), in: match)
                == nil)
        #expect(
            AntigravityRequestCoordinator.row(
                for: .acceptAndRemember(.rule), in: match, policy: .all)
                == nil)
        #expect(
            AntigravityRequestCoordinator.row(
                for: .acceptAndRemember(.session), in: match, policy: .all)?.number == 2)
        #expect(AntigravityRequestCoordinator.row(for: .acceptForSession, in: match) == nil)
    }
}
