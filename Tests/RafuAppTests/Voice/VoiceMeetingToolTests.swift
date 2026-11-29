import Foundation
import RafuCore
import Testing

@testable import RafuApp

// MARK: Fakes

/// One ordered list of what happened, so a test can check the order.
@MainActor
private final class Journal {
    private(set) var events: [String] = []
    func add(_ event: String) { events.append(event) }
    func count(_ event: String) -> Int { events.filter { $0 == event }.count }
}

/// A voice host that records the Confirm requests, answers each with one
/// scripted answer, and can close "its session" like `VoiceSession` does.
@MainActor
private final class MeetingVoiceHost: VoiceToolHost, VoiceRecordingHandoff {
    let callerID = UUID()
    let personaName = "Rafu"
    let voicePreferences: VoicePreferences
    let undoLedger = VoiceUndoLedger()
    var generatedViewHost: (any GeneratedViewHost)?
    var answer: VoiceConfirmAnswer = .allowOnce
    private let journal: Journal
    private(set) var requests: [VoiceConfirmRequest] = []
    private(set) var grants: Set<String> = []

    init(journal: Journal) {
        self.journal = journal
        voicePreferences = VoicePreferences(
            suiteName: TestDefaultsSuite.name("dev.rafu.voice-meeting-host"))
    }

    func voiceTarget() -> VoiceTarget? { nil }
    func voiceWorkspaces() -> [WorkspaceSession] { [] }
    func voiceStatus() -> VoiceJSON { .object([:]) }
    func latchFromTool() {}
    func confirm(_ request: VoiceConfirmRequest) async -> VoiceConfirmAnswer {
        requests.append(request)
        journal.add("confirm")
        return answer
    }
    func resolveConfirm(_ answer: VoiceConfirmAnswer) -> VoiceConfirmResolution { .nothingPending }
    func hasSessionGrant(_ key: String) -> Bool { grants.contains(key) }
    func grantForSession(_ key: String) { grants.insert(key) }
    func noteBoardEffect(_ title: String, detail: String) {}
    func viewStreamHandle(for callID: String) -> (any GeneratedViewStreamHandle)? { nil }
    func takeViewStreamHandle(for callID: String) {}
    func closeForRecording() async { journal.add("close") }
}

/// A Meetings session model with handlers that record each call, and the
/// access value that voice uses to reach it.
@MainActor
private final class MeetingProbe {
    let journal: Journal
    let session = MeetingsSessionModel()
    var isSupported = true
    var resolves = true
    var hasFeature = true
    var windowOpens = true
    private(set) var resolveCalls = 0

    init(journal: Journal, state: MeetingRecorderState = .idle, driver: Bool = true) {
        self.journal = journal
        session.isDriverInstalled = driver
        session.recorderState = state
        session.handlers.start = { _ in journal.add("start") }
        session.handlers.pause = { journal.add("pause") }
        session.handlers.resume = { journal.add("resume") }
        session.handlers.stop = { journal.add("stop") }
    }

    var control: VoiceMeetingControl {
        VoiceMeetingControl(
            isSupported: { self.isSupported },
            existingSession: { self.hasFeature ? self.session : nil },
            resolveSession: {
                self.resolveCalls += 1
                return self.resolves ? self.session : nil
            },
            openWindow: {
                self.journal.add("open")
                return self.windowOpens
            })
    }

    func run(
        _ name: String, _ arguments: String = "{}", host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        await VoiceMeetingControl.$override.withValue(control) {
            await VoiceToolExecutor.run(name: name, argumentsJSON: arguments, host: host)
        }
    }

    func record(_ action: String, host: any VoiceToolHost) async -> VoiceToolOutcome {
        await run("meeting_record", #"{"action":"\#(action)"}"#, host: host)
    }
}

@MainActor
private func reply(_ outcome: VoiceToolOutcome) throws -> [String: Any] {
    try #require(
        try JSONSerialization.jsonObject(with: Data(outcome.output.utf8)) as? [String: Any])
}

@MainActor
private func errorCode(_ outcome: VoiceToolOutcome) throws -> String? {
    try reply(outcome)["error"] as? String
}

/// A reply holds only these keys: voice reads no meeting.
@MainActor
private func expectFixedKeys(_ outcome: VoiceToolOutcome) throws {
    let keys = Set(try reply(outcome).keys)
    #expect(keys.isSubset(of: ["ok", "state", "error", "message"]), Comment(rawValue: "\(keys)"))
}

// MARK: Runner

@MainActor
@Suite("Voice Meetings tools: runner")
struct VoiceMeetingToolTests {
    private let meeting = MeetingID()

    @Test("Start with Allow: one card with no session grant, then close, open, start, in order")
    func startAllowed() async throws {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        let probe = MeetingProbe(journal: journal)
        let outcome = await probe.record("start", host: host)
        #expect(!outcome.isError)
        #expect(journal.events == ["confirm", "close", "open", "start"])
        let request = try #require(host.requests.first)
        #expect(host.requests.count == 1)
        #expect(request.toolName == "meeting_record")
        #expect(request.tool == nil)
        #expect(!request.offersSessionGrant)
        #expect(!request.isDestructive)
        #expect(request.title == VoiceMeetingTools.startTitle)
        #expect(request.summary == VoiceMeetingTools.startSummary)
        #expect(
            VoiceConfirmCard.actions(for: request, answer: { _ in }).map(\.title) == ["Allow Once"])
        try expectFixedKeys(outcome)
    }

    @Test("An answer of Allow for This Session still stores no grant")
    func noGrant() async {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        host.answer = .allowForSession
        let probe = MeetingProbe(journal: journal)
        _ = await probe.record("start", host: host)
        #expect(host.grants.isEmpty)
        #expect(journal.count("start") == 1)
        // The next start asks again.
        _ = await probe.record("start", host: host)
        #expect(host.requests.count == 2)
    }

    @Test(
        "Cancel, timeout and busy start nothing and close nothing",
        arguments: [
            (VoiceConfirmAnswer.cancel, "cancelled"),
            (VoiceConfirmAnswer.timedOut, "confirm_timeout"),
            (VoiceConfirmAnswer.busy, "confirm_busy"),
        ])
    func refusals(answer: VoiceConfirmAnswer, code: String) async throws {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        host.answer = answer
        let probe = MeetingProbe(journal: journal)
        let outcome = await probe.record("start", host: host)
        #expect(try errorCode(outcome) == code)
        #expect(journal.events == ["confirm"])
        try expectFixedKeys(outcome)
    }

    @Test("With no window for the card, the Meetings window opens and nothing starts")
    func noWindow() async throws {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        host.answer = .noWindow
        let probe = MeetingProbe(journal: journal)
        let outcome = await probe.record("start", host: host)
        #expect(try errorCode(outcome) == "no_window")
        #expect(outcome.message == VoiceMeetingTools.noWindowMessage)
        #expect(outcome.message?.contains("Select Start Recording") == true)
        #expect(journal.events == ["confirm", "open"])
        try expectFixedKeys(outcome)
    }

    @Test("A recording that cannot start shows no card")
    func cannotStart() async throws {
        for (state, driver) in [
            (MeetingRecorderState.recording(meeting), true),
            (.starting, true),
            (.stopping(meeting), true),
            (.idle, false),
        ] {
            let journal = Journal()
            let host = MeetingVoiceHost(journal: journal)
            let probe = MeetingProbe(journal: journal, state: state, driver: driver)
            let outcome = await probe.record("start", host: host)
            #expect(try errorCode(outcome) == "cannot_start")
            #expect(host.requests.isEmpty)
            #expect(journal.events.isEmpty)
            try expectFixedKeys(outcome)
        }
    }

    @Test("Meetings not available: the access value is asked, no card, no handler runs")
    func notAvailable() async throws {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        let probe = MeetingProbe(journal: journal)
        probe.resolves = false
        probe.isSupported = false
        let old = await probe.record("start", host: host)
        #expect(try errorCode(old) == "meetings_unavailable")
        #expect(old.message == VoiceMeetingTools.macOSMessage)
        probe.isSupported = true
        let other = await probe.record("start", host: host)
        #expect(try errorCode(other) == "meetings_unavailable")
        #expect(other.message == VoiceMeetingTools.unavailableMessage)
        #expect(probe.resolveCalls == 2)
        #expect(host.requests.isEmpty)
        #expect(journal.events.isEmpty)
        try expectFixedKeys(old)
        try expectFixedKeys(other)
    }

    @Test("Stop, pause and resume show no card and run once in a state that allows them")
    func controlsInAllowedStates() async throws {
        let cases: [(String, MeetingRecorderState)] = [
            ("stop", .recording(meeting)), ("stop", .paused(meeting)),
            ("pause", .recording(meeting)), ("resume", .paused(meeting)),
        ]
        for (action, state) in cases {
            let journal = Journal()
            let host = MeetingVoiceHost(journal: journal)
            let probe = MeetingProbe(journal: journal, state: state)
            let outcome = await probe.record(action, host: host)
            #expect(!outcome.isError, Comment(rawValue: action))
            #expect(journal.events == [action], Comment(rawValue: action))
            #expect(host.requests.isEmpty)
            try expectFixedKeys(outcome)
        }
    }

    @Test("Stop, pause and resume answer an error in each other state and run nothing")
    func controlsInOtherStates() async throws {
        let cases: [(String, MeetingRecorderState, String)] = [
            ("stop", .idle, "not_recording"), ("stop", .starting, "not_recording"),
            ("stop", .stopping(meeting), "not_recording"),
            ("stop", .problem(.noBuffers), "not_recording"),
            ("pause", .idle, "not_recording"), ("pause", .paused(meeting), "wrong_state"),
            ("resume", .idle, "not_recording"), ("resume", .recording(meeting), "wrong_state"),
        ]
        for (action, state, code) in cases {
            let journal = Journal()
            let host = MeetingVoiceHost(journal: journal)
            let probe = MeetingProbe(journal: journal, state: state)
            let outcome = await probe.record(action, host: host)
            #expect(try errorCode(outcome) == code, Comment(rawValue: "\(action) \(state)"))
            #expect(journal.events.isEmpty)
            #expect(host.requests.isEmpty)
            try expectFixedKeys(outcome)
        }
    }

    @Test("Stop with no feature made answers not_recording and does not make the feature")
    func stopWithoutFeature() async throws {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        let probe = MeetingProbe(journal: journal, state: .recording(meeting))
        probe.hasFeature = false
        let outcome = await probe.record("stop", host: host)
        #expect(try errorCode(outcome) == "not_recording")
        #expect(probe.resolveCalls == 0)
        #expect(journal.events.isEmpty)
    }

    @Test("Status with no feature says not_recording and never makes the feature")
    func statusWithoutFeature() async throws {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        let probe = MeetingProbe(journal: journal)
        probe.hasFeature = false
        let outcome = await probe.run("meetings_status", host: host)
        #expect(try reply(outcome)["state"] as? String == "not_recording")
        #expect(try reply(outcome)["ok"] as? Bool == true)
        #expect(probe.resolveCalls == 0)
        try expectFixedKeys(outcome)
    }

    @Test("Status says the state word and nothing else")
    func statusWords() async throws {
        let cases: [(MeetingRecorderState, String)] = [
            (.idle, "not_recording"), (.starting, "starting"), (.recording(meeting), "recording"),
            (.paused(meeting), "paused"), (.stopping(meeting), "stopping"),
            (.problem(.diskFull), "problem"),
        ]
        for (state, word) in cases {
            let journal = Journal()
            let host = MeetingVoiceHost(journal: journal)
            let probe = MeetingProbe(journal: journal, state: state)
            probe.session.liveTitle = "Secret Quarterly Plan"
            let outcome = await probe.run("meetings_status", host: host)
            #expect(try reply(outcome)["state"] as? String == word)
            #expect(Set(try reply(outcome).keys) == ["ok", "state"])
            #expect(!outcome.output.contains("Secret"))
            #expect(!outcome.output.contains(meeting.rawValue.uuidString))
            #expect(probe.resolveCalls == 0)
            #expect(host.requests.isEmpty)
        }
    }

    @Test("Open opens the window, and says why it could not")
    func openWindow() async throws {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        let probe = MeetingProbe(journal: journal)
        let opened = await probe.run("meetings_open", host: host)
        #expect(!opened.isError)
        #expect(journal.events == ["open"])
        probe.windowOpens = false
        let refused = await probe.run("meetings_open", host: host)
        #expect(try errorCode(refused) == "meetings_unavailable")
        probe.isSupported = false
        let old = await probe.run("meetings_open", host: host)
        #expect(old.message == VoiceMeetingTools.macOSMessage)
        // It never makes the feature and never shows a card.
        #expect(probe.resolveCalls == 0)
        #expect(host.requests.isEmpty)
        try expectFixedKeys(opened)
        try expectFixedKeys(refused)
    }

    @Test("A missing or unknown action is an invalid argument")
    func invalidAction() async throws {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        let probe = MeetingProbe(journal: journal)
        for arguments in ["{}", #"{"action":"delete"}"#, #"{"action":3}"#] {
            let outcome = await probe.run("meeting_record", arguments, host: host)
            #expect(try errorCode(outcome) == "invalid_arguments", Comment(rawValue: arguments))
        }
        #expect(journal.events.isEmpty)
        #expect(host.requests.isEmpty)
    }

    @Test("The hidden board meeting tools stay refused; this runner never sees them")
    func boardMeetingToolsStayRefused() async throws {
        let journal = Journal()
        let host = MeetingVoiceHost(journal: journal)
        let probe = MeetingProbe(journal: journal)
        for name in ["meeting_access", "meeting_search", "meeting_read"] {
            let outcome = await probe.run(name, host: host)
            #expect(outcome.isError, Comment(rawValue: name))
            #expect(outcome.summary != "ok", Comment(rawValue: name))
        }
        #expect(journal.events.isEmpty)
        #expect(host.requests.isEmpty)
    }

    @Test("The runner answers unknown_tool for a name it does not declare")
    func unknownName() async {
        let host = MeetingVoiceHost(journal: Journal())
        let outcome = await VoiceToolExecutor.runMeetingTool(
            "no_such_tool", arguments: [:], host: host)
        #expect(outcome.summary == "unknown_tool")
    }
}

// MARK: Voice session

@MainActor
private struct SessionFixture {
    let transport = ScriptedLiveTransport()
    let audio = FakeVoiceAudio()
    let confirm = ConfirmProbe()
    let voice: VoiceSession
    let suite: String
    /// What a test says about a meeting now; the default answers no.
    let meetingBlocks: BlockFlag

    @MainActor
    final class BlockFlag {
        var isOn = false
    }

    init(confirmAnswer: VoiceConfirmAnswer? = nil) {
        suite = TestDefaultsSuite.name("dev.rafu.voice-meeting-tests")
        let transport = transport
        let audio = audio
        let flag = BlockFlag()
        meetingBlocks = flag
        confirm.autoAnswer = confirmAnswer
        var dependencies = VoiceSession.Dependencies(
            makeTransport: { _ in transport }, openAIKey: { "test-key" },
            requestMicrophone: { true }, makeAudio: { (audio, audio) },
            preferences: VoicePreferences(suiteName: suite), costSuiteName: suite)
        dependencies.target = { nil }
        dependencies.workspaces = { [] }
        dependencies.runsClock = false
        dependencies.startTimeout = .seconds(5)
        dependencies.closeTimeout = .seconds(5)
        dependencies.presentConfirm = confirm.presenter
        dependencies.meetingBlocksVoice = { flag.isOn }
        voice = VoiceSession(dependencies: dependencies)
    }
}

@MainActor
@Suite("Voice Meetings tools: session")
struct VoiceMeetingSessionTests {
    @Test("A start by voice closes the real session inside its own tool call, then records")
    func sessionClosesInsideItsOwnCall() async throws {
        let fixture = SessionFixture(confirmAnswer: .allowOnce)
        defer { TestDefaultsSuite.remove(fixture.suite) }
        let voice = fixture.voice
        let journal = Journal()
        let probe = MeetingProbe(journal: journal)
        // What is true at the moment the recording starts.
        probe.session.handlers.start = { _ in
            journal.add(
                "start(open: \(voice.hasOpenSession), playing: \(fixture.audio.playing), "
                    + "capturing: \(fixture.audio.isCapturing), "
                    + "cancelled: \(fixture.transport.isCancelled))")
        }
        try await VoiceMeetingControl.$override.withValue(probe.control) {
            voice.toggleLatched()
            try await until("listening") { voice.blobState == .listeningLatched }
            fixture.transport.push(
                #"{"type":"response.event","event":{"type":"response.output_item.done","item":{"type":"function_call","call_id":"call_m","name":"meeting_record","arguments":"{\"action\":\"start\"}"}}}"#
            )
            try await until("recording started") {
                journal.events.contains { $0.hasPrefix("start(") }
            }
        }
        #expect(
            journal.events == [
                "open",
                "start(open: false, playing: false, capturing: false, cancelled: true)",
            ])
        #expect(fixture.confirm.requests.count == 1)
        #expect(fixture.confirm.requests.first?.offersSessionGrant == false)
        #expect(!voice.hasOpenSession)
        #expect(voice.blobState == .idle)
        // The closed session drops the result of its own call.
        #expect(fixture.transport.sent(type: "response.item.create").isEmpty)
        // A mute may follow the close frame (the mic stops in its own task).
        #expect(fixture.transport.types().contains("session.close"))
    }

    @Test("Cancel on the card keeps the voice session open and starts nothing")
    func cancelKeepsSession() async throws {
        let fixture = SessionFixture(confirmAnswer: .cancel)
        defer { TestDefaultsSuite.remove(fixture.suite) }
        let voice = fixture.voice
        let journal = Journal()
        let probe = MeetingProbe(journal: journal)
        try await VoiceMeetingControl.$override.withValue(probe.control) {
            voice.toggleLatched()
            try await until("listening") { voice.blobState == .listeningLatched }
            fixture.transport.push(
                #"{"type":"response.event","event":{"type":"response.output_item.done","item":{"type":"function_call","call_id":"call_c","name":"meeting_record","arguments":"{\"action\":\"start\"}"}}}"#
            )
            try await until("the answer") {
                !fixture.transport.sent(type: "response.item.create").isEmpty
            }
        }
        #expect(journal.events.isEmpty)
        #expect(voice.hasOpenSession)
        let output = try #require(fixture.transport.sent(type: "response.item.create").first)
        #expect(output.contains("cancelled"))
        await voice.close()
    }

    // MARK: Guard

    @Test("While a meeting records, the key and Start Listening open no session")
    func guardBlocks() async throws {
        let fixture = SessionFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        let voice = fixture.voice
        fixture.meetingBlocks.isOn = true
        voice.beginHold()
        #expect(voice.blobState == .idle)
        #expect(voice.hint == VoiceMeetingGuard.hint)
        #expect(!voice.hasOpenSession)
        voice.endHold()
        voice.toggleLatched()
        #expect(voice.blobState == .idle)
        #expect(voice.hint == VoiceMeetingGuard.hint)
        #expect(!voice.hasOpenSession)
        #expect(fixture.transport.sent.isEmpty)
        #expect(fixture.audio.playbackStarts == 0)
        #expect(fixture.audio.captureStarts == 0)
    }

    @Test("With no meeting recording, the key opens a session as before")
    func guardOffOpens() async throws {
        let fixture = SessionFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        let voice = fixture.voice
        voice.beginHold()
        #expect(voice.blobState == .connecting)
        #expect(voice.hint == nil)
        try await until("listening") { voice.blobState == .listeningHeld }
        await voice.close()
    }

    @Test("The guard never changes a session that is already open")
    func guardKeepsOpenSession() async throws {
        let fixture = SessionFixture()
        defer { TestDefaultsSuite.remove(fixture.suite) }
        let voice = fixture.voice
        voice.toggleLatched()
        try await until("listening") { voice.blobState == .listeningLatched }
        fixture.meetingBlocks.isOn = true
        voice.toggleLatched()
        #expect(voice.blobState != .idle)
        #expect(voice.hint != VoiceMeetingGuard.hint)
        #expect(voice.hasOpenSession)
        await voice.close()
    }

    @Test("The guard constant is on until hand check 8 passes")
    func guardConstant() {
        #expect(VoiceMeetingGuard.isOn)
    }
}
