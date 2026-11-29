import Foundation
import RafuCore
import Testing

@testable import RafuApp

/// A voice host with a real workspace session and board, and a scripted
/// answer for the Confirm card.
@MainActor
private final class AppToolHost: VoiceToolHost {
    let callerID = UUID()
    let personaName = "Rafu"
    let voicePreferences: VoicePreferences
    let undoLedger = VoiceUndoLedger()
    var generatedViewHost: (any GeneratedViewHost)?
    let session: WorkspaceSession
    let board: CanvasBoardState?
    var answer: VoiceConfirmAnswer = .allowOnce
    private(set) var requests: [VoiceConfirmRequest] = []

    init(session: WorkspaceSession, board: CanvasBoardState?, suite: String) {
        self.session = session
        self.board = board
        voicePreferences = VoicePreferences(suiteName: suite)
    }

    func voiceTarget() -> VoiceTarget? { VoiceTarget(session: session, board: board) }
    func voiceWorkspaces() -> [WorkspaceSession] { [session] }
    func voiceStatus() -> VoiceJSON { .object([:]) }
    func latchFromTool() {}
    func confirm(_ request: VoiceConfirmRequest) async -> VoiceConfirmAnswer {
        requests.append(request)
        return answer
    }
    func resolveConfirm(_ answer: VoiceConfirmAnswer) -> VoiceConfirmResolution { .nothingPending }
    func hasSessionGrant(_ key: String) -> Bool { false }
    func grantForSession(_ key: String) {}
    func noteBoardEffect(_ title: String, detail: String) {}
    func viewStreamHandle(for callID: String) -> (any GeneratedViewStreamHandle)? { nil }
    func takeViewStreamHandle(for callID: String) {}
}

/// Removes the fixture's temporary workspace.
private final class AppToolScratchFolder: Sendable {
    let url = FileManager.default.temporaryDirectory.appending(
        path: "rafu-app-tool-\(UUID().uuidString)")
    init() { try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true) }
    deinit { try? FileManager.default.removeItem(at: url) }
}

/// Records each effect; nothing opens a window, sends a media command or
/// reads the real Agent History.
@MainActor
private final class EffectsRecorder {
    var windowOpens = true
    var media = VoiceAppMediaState.ready
    var sessions: [AgentHistorySessionSummary]?
    var folders = ["/work/app"]
    private(set) var openCalls = 0
    private(set) var commands: [NowPlayingCommand] = []
    private(set) var resumed: [AgentHistorySessionKey] = []

    var effects: VoiceAppEffects {
        VoiceAppEffects(
            openWindow: { [self] in
                openCalls += 1
                return windowOpens
            },
            mediaState: { [self] in media },
            sendMedia: { [self] command in commands.append(command) },
            historySessions: { [self] in sessions },
            windowFolders: { [self] _ in folders },
            resume: { [self] summary, _, _ in resumed.append(summary.key) })
    }
}

private func session(
    _ provider: AgentHistoryProvider, id: String, title: String = "Fix the parser",
    folder: String = "/work/app", updated: TimeInterval = 100
) -> AgentHistorySessionSummary {
    AgentHistorySessionSummary(
        key: AgentHistorySessionKey(provider: provider, sessionID: id), title: title,
        projectPath: folder, startedAt: nil, updatedAt: Date(timeIntervalSince1970: updated),
        gitBranch: nil, messageCount: 1, isMessageCountEstimated: false,
        fileURL: URL(fileURLWithPath: "/tmp/\(id).jsonl"), fileSize: 1,
        modificationDate: Date(timeIntervalSince1970: 0))
}

@MainActor
private struct AppToolFixture {
    let host: AppToolHost
    let recorder = EffectsRecorder()
    let suite: String
    private let scratch = AppToolScratchFolder()

    init(mode: CanvasAgentControlMode = .ask, hasBoard: Bool = true) async throws {
        let scratch = scratch
        suite = TestDefaultsSuite.name("dev.rafu.app-tool-tests")
        let workspace = WorkspaceSession(
            restorationStore: WorkspaceRestorationStore(
                defaultsSuiteName: TestDefaultsSuite.name("dev.rafu.app-tool-restoration"),
                bookmarkMaker: { _ in throw CancellationError() }),
            closeSaveTracker: WorkspaceCloseSaveTracker(),
            canvasStore: WorkspaceCanvasStore(
                persistence: CanvasPersistenceStore(directory: scratch.url.appending(path: "state"))
            ))
        #expect(await workspace.canvas.configure(root: scratch.url))
        var board: CanvasBoardState?
        if hasBoard {
            board = try #require(await workspace.canvas.create(title: "App tool test"))
            board?.setAgentControlMode(mode)
        }
        host = AppToolHost(session: workspace, board: board, suite: suite)
    }

    func run(_ name: String, _ arguments: String = "{}") async -> VoiceToolOutcome {
        let effects = recorder.effects
        return await VoiceAppEffects.$current.withValue(effects) {
            await VoiceToolExecutor.run(name: name, argumentsJSON: arguments, host: host)
        }
    }

    /// Every text the backend or the timeline can see for one outcome.
    func visibleText(_ outcome: VoiceToolOutcome) -> String {
        [outcome.output, outcome.summary, outcome.message ?? ""].joined(separator: "\n")
    }
}

@Suite("Voice app tools")
@MainActor
struct VoiceAppToolTests {
    // MARK: new_window

    @Test("new_window opens one window and answers ok")
    func newWindowOpens() async throws {
        let fixture = try await AppToolFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        let outcome = await fixture.run("new_window")
        #expect(!outcome.isError)
        #expect(outcome.summary == "ok")
        #expect(fixture.recorder.openCalls == 1)
    }

    @Test("new_window works with no Ensemble showing")
    func newWindowNeedsNoBoard() async throws {
        let fixture = try await AppToolFixture(hasBoard: false)
        defer { TestDefaultsSuite.remove(fixture.suite) }
        let outcome = await fixture.run("new_window")
        #expect(outcome.summary == "ok")
        #expect(fixture.recorder.openCalls == 1)
    }

    @Test("new_window answers cannot_open_window when no window host exists")
    func newWindowFails() async throws {
        let fixture = try await AppToolFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.windowOpens = false
        let outcome = await fixture.run("new_window")
        #expect(outcome.isError)
        #expect(outcome.summary == "cannot_open_window")
        #expect(outcome.message == VoiceToolExecutor.cannotOpenWindowMessage)
    }

    // MARK: now_playing

    @Test("Each now_playing action sends its command once and answers ok only")
    func nowPlayingSends() async throws {
        let fixture = try await AppToolFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        for (action, command) in [
            ("play_pause", NowPlayingCommand.playPause), ("next", .next), ("previous", .previous),
        ] {
            let before = fixture.recorder.commands.count
            let outcome = await fixture.run("now_playing", #"{"action":"\#(action)"}"#)
            #expect(!outcome.isError, Comment(rawValue: action))
            #expect(outcome.summary == "ok")
            #expect(outcome.output == VoiceJSON.object(["status": "ok"]).jsonString())
            #expect(fixture.recorder.commands.count == before + 1)
            #expect(fixture.recorder.commands.last == command)
        }
        #expect(fixture.recorder.commands.count == 3)
    }

    @Test("A state that is not ready sends nothing and names the fix")
    func nowPlayingNotReady() async throws {
        let fixture = try await AppToolFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        for state in [
            VoiceAppMediaState.notConnected, .needsPermission, .unavailable,
        ] {
            fixture.recorder.media = state
            let outcome = await fixture.run("now_playing", #"{"action":"next"}"#)
            #expect(outcome.isError, Comment(rawValue: "\(state)"))
        }
        #expect(fixture.recorder.commands.isEmpty)
        fixture.recorder.media = .notConnected
        let outcome = await fixture.run("now_playing", #"{"action":"next"}"#)
        #expect(outcome.message == "Connect Now Playing in Rafu's notch panel first.")
    }

    @Test("A bad action sends nothing")
    func nowPlayingBadAction() async throws {
        let fixture = try await AppToolFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        for arguments in ["{}", #"{"action":"stop"}"#, #"{"action":7}"#] {
            let outcome = await fixture.run("now_playing", arguments)
            #expect(outcome.summary == "invalid_arguments", Comment(rawValue: arguments))
        }
        #expect(fixture.recorder.commands.isEmpty)
    }

    // MARK: agent_resume

    @Test("agent_resume with no Ensemble answers no_ensemble")
    func resumeNoBoard() async throws {
        let fixture = try await AppToolFixture(hasBoard: false)
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.sessions = [session(.codex, id: "a")]
        let outcome = await fixture.run("agent_resume", #"{"agent":"codex"}"#)
        #expect(outcome.summary == "no_ensemble")
        #expect(outcome.message == VoiceToolExecutor.noBoardMessage)
        #expect(fixture.recorder.resumed.isEmpty)
        #expect(fixture.host.requests.isEmpty)
    }

    @Test("agent_resume with a bad agent answers invalid_arguments")
    func resumeBadAgent() async throws {
        let fixture = try await AppToolFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.sessions = [session(.codex, id: "a")]
        for arguments in ["{}", #"{"agent":"gemini"}"#] {
            let outcome = await fixture.run("agent_resume", arguments)
            #expect(outcome.summary == "invalid_arguments", Comment(rawValue: arguments))
        }
        #expect(fixture.recorder.resumed.isEmpty)
    }

    @Test("agent_resume while history is not loaded answers history_loading")
    func resumeHistoryLoading() async throws {
        let fixture = try await AppToolFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.sessions = nil
        let outcome = await fixture.run("agent_resume", #"{"agent":"codex"}"#)
        #expect(outcome.summary == "history_loading")
        #expect(outcome.message == "Agent History is loading. Ask again in a moment.")
        #expect(fixture.host.requests.isEmpty)
        #expect(fixture.recorder.resumed.isEmpty)
    }

    @Test("agent_resume with no session of that agent here answers no_session")
    func resumeNoSession() async throws {
        let fixture = try await AppToolFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.sessions = [
            session(.claudeCode, id: "a"), session(.codex, id: "b", folder: "/elsewhere"),
        ]
        let outcome = await fixture.run("agent_resume", #"{"agent":"codex"}"#)
        #expect(outcome.summary == "no_session")
        #expect(fixture.host.requests.isEmpty)
        #expect(fixture.recorder.resumed.isEmpty)
    }

    @Test("Off refuses with no card and no resume")
    func resumeOff() async throws {
        let fixture = try await AppToolFixture(mode: .off)
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.sessions = [session(.codex, id: "a")]
        let outcome = await fixture.run("agent_resume", #"{"agent":"codex"}"#)
        #expect(outcome.summary == "agent_control_off")
        #expect(outcome.message == VoicePolicy.offMessage)
        #expect(fixture.host.requests.isEmpty)
        #expect(fixture.recorder.resumed.isEmpty)
    }

    @Test("Ask shows the card, then resumes the newest session once")
    func resumeAsk() async throws {
        let fixture = try await AppToolFixture(mode: .ask)
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.sessions = [
            session(.codex, id: "old", title: "Older work", updated: 100),
            session(.codex, id: "new", title: "Fix the parser", updated: 900),
            session(.claudeCode, id: "other", updated: 999),
        ]
        let outcome = await fixture.run("agent_resume", #"{"agent":"codex"}"#)
        #expect(!outcome.isError)
        #expect(outcome.summary == "ok")
        #expect(fixture.recorder.resumed.map(\.sessionID) == ["new"])
        let request = try #require(fixture.host.requests.first)
        #expect(fixture.host.requests.count == 1)
        #expect(request.toolName == "agent_resume")
        #expect(request.title == "Resume the newest Codex session here?")
        #expect(request.summary == ["Session: Fix the parser", "Folder: app"])
        #expect(!request.offersSessionGrant)
    }

    @Test("Cancelling the card resumes nothing")
    func resumeAskCancel() async throws {
        let fixture = try await AppToolFixture(mode: .ask)
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.sessions = [session(.codex, id: "a")]
        fixture.host.answer = .cancel
        let outcome = await fixture.run("agent_resume", #"{"agent":"codex"}"#)
        #expect(outcome.summary == "cancelled")
        #expect(fixture.host.requests.count == 1)
        #expect(fixture.recorder.resumed.isEmpty)
    }

    @Test("Allow resumes with no card")
    func resumeAllow() async throws {
        let fixture = try await AppToolFixture(mode: .allow)
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.sessions = [session(.claudeCode, id: "a")]
        let outcome = await fixture.run("agent_resume", #"{"agent":"claude code"}"#)
        #expect(outcome.summary == "ok")
        #expect(fixture.host.requests.isEmpty)
        #expect(fixture.recorder.resumed.map(\.provider) == [.claudeCode])
        #expect(outcome.output.contains(#""agent":"claude""#))
    }

    @Test("A spoken name for Antigravity resumes an agy session")
    func resumeAgy() async throws {
        let fixture = try await AppToolFixture(mode: .allow)
        defer { TestDefaultsSuite.remove(fixture.suite) }
        fixture.recorder.sessions = [session(.antigravity, id: "g")]
        let outcome = await fixture.run("agent_resume", #"{"agent":"antigravity"}"#)
        #expect(outcome.summary == "ok")
        #expect(fixture.recorder.resumed.map(\.provider) == [.antigravity])
    }

    // MARK: Privacy

    @Test("No title, prompt or folder path from a session is in a reply, summary or message")
    func privacy() async throws {
        let marker = "SECRETMARKER-4711"
        for mode in [CanvasAgentControlMode.allow, .ask, .off] {
            let fixture = try await AppToolFixture(mode: mode)
            defer { TestDefaultsSuite.remove(fixture.suite) }
            fixture.recorder.folders = ["/\(marker)/app"]
            fixture.recorder.sessions = [
                session(.codex, id: "a", title: "Prompt with \(marker)", folder: "/\(marker)/app")
            ]
            var outcomes = [await fixture.run("agent_resume", #"{"agent":"codex"}"#)]
            fixture.recorder.sessions = nil
            outcomes.append(await fixture.run("agent_resume", #"{"agent":"codex"}"#))
            fixture.recorder.sessions = []
            outcomes.append(await fixture.run("agent_resume", #"{"agent":"codex"}"#))
            for outcome in outcomes {
                #expect(
                    !fixture.visibleText(outcome).contains(marker), Comment(rawValue: "\(mode)"))
            }
            if mode == .ask {
                // The title is on the Mac's card, which is local.
                let request = try #require(fixture.host.requests.first)
                #expect(request.summary.contains { $0.contains(marker) })
                #expect(!request.summary.contains { $0.contains("/\(marker)/app") })
            }
        }
    }

    // MARK: Area

    @Test("The three tools reach the runner and no other name does")
    func routing() async throws {
        let fixture = try await AppToolFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        let outcome = await VoiceToolExecutor.runAppTool(
            "no_such_tool", arguments: [:], host: fixture.host)
        #expect(outcome.summary == "unknown_tool")
        #expect(
            VoiceToolExecutor.appRoutes.first { $0.area.id == "app" }?.area.tools.map(\.name)
                == ["new_window", "now_playing", "agent_resume"])
    }
}
