import Foundation
import RafuCore
import Testing

@testable import RafuApp

// MARK: Fakes

/// A voice host that records the Confirm requests and answers each with one
/// scripted answer.
@MainActor
private final class ReadingVoiceHost: VoiceToolHost {
    let callerID = UUID()
    let personaName = "Rafu"
    let voicePreferences = VoicePreferences(
        suiteName: TestDefaultsSuite.name("dev.rafu.voice-meeting-reading-host"))
    let undoLedger = VoiceUndoLedger()
    var generatedViewHost: (any GeneratedViewHost)?
    var answer: VoiceConfirmAnswer = .allowOnce
    private(set) var requests: [VoiceConfirmRequest] = []

    func voiceTarget() -> VoiceTarget? { nil }
    func voiceWorkspaces() -> [WorkspaceSession] { [] }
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

/// A library whose every call throws an error that holds a path.
private struct PathError: Error, CustomStringConvertible {
    var description: String { "/Users/someone/Library/Rafu/secret-path/turns.json" }
}

private struct ThrowingStore: MeetingStoring {
    func create(title: String, startDate: Date) async throws -> MeetingSummaryRecord {
        throw PathError()
    }
    func list() async throws -> [MeetingSummaryRecord] { throw PathError() }
    func summary(of meeting: MeetingID) async throws -> MeetingSummaryRecord? { throw PathError() }
    func appendTurns(_ turns: [MeetingTurn], to meeting: MeetingID, expectedVersion: Int)
        async throws -> Int
    { throw PathError() }
    func turns(of meeting: MeetingID, after: MeetingTurnID?, limit: Int) async throws
        -> MeetingTurnPage
    { throw PathError() }
    func setState(_ state: MeetingState, of meeting: MeetingID, expectedVersion: Int)
        async throws -> Int
    { throw PathError() }
    func rename(_ meeting: MeetingID, title: String, expectedVersion: Int) async throws -> Int {
        throw PathError()
    }
    func renameSpeaker(
        _ label: MeetingSpeakerLabel, to name: String, in meeting: MeetingID,
        expectedVersion: Int
    ) async throws -> Int { throw PathError() }
    func delete(_ meeting: MeetingID) async throws { throw PathError() }
    func search(_ query: String, limit: Int) async throws -> [MeetingSearchHit] {
        throw PathError()
    }
    func agentPacketText(of meeting: MeetingID) async throws -> String { throw PathError() }
    func exportMarkdown(of meeting: MeetingID) async throws -> String { throw PathError() }
    func sizeOnDisk(of meeting: MeetingID) async throws -> MeetingSizes { throw PathError() }
    func applyAudioRetention(_ retention: MeetingAudioRetention, now: Date) async throws {
        throw PathError()
    }
    func audioFolder(for meeting: MeetingID) async throws -> URL { throw PathError() }
}

/// A real `MeetingStore` at a temporary root with one ready meeting (45
/// turns of 300 characters, two speakers) and one that is still processing.
/// All data is synthetic. It counts each call of the store closure, of the
/// session closure, of the window opener and of the clipboard copy.
@MainActor
private final class ReadingFixture {
    static let marker = "zqxvoicemarker"
    static let longTurn = String(repeating: "pelican budget words ", count: 15)

    let base: URL
    let store: MeetingStore
    let session = MeetingsSessionModel()
    var voice: MeetingVoiceAccess = .off
    var storeOverride: (any MeetingStoring)?
    var windowOpens = true
    private(set) var storeCalls = 0
    private(set) var sessionCalls = 0
    private(set) var opened: [MeetingID] = []
    private(set) var copied: [MeetingID] = []
    private(set) var summaryRuns = 0
    private(set) var ready: MeetingSummaryRecord!
    private(set) var processing: MeetingSummaryRecord!

    init() {
        base = FileManager.default.temporaryDirectory
            .appending(path: "\(Self.marker)-\(UUID().uuidString)", directoryHint: .isDirectory)
        store = MeetingStore(
            rootDirectory: base.appending(path: "Library", directoryHint: .isDirectory),
            snapshotRoot: base.appending(path: "Snapshots", directoryHint: .isDirectory))
        session.summaryHandlers.make = { [unowned self] _ in summaryRuns += 1 }
    }

    var reading: VoiceMeetingReading {
        VoiceMeetingReading(
            voiceAccess: { [unowned self] in voice },
            store: { [unowned self] in
                storeCalls += 1
                return storeOverride ?? store
            },
            session: { [unowned self] in
                sessionCalls += 1
                return session
            },
            openMeeting: { [unowned self] meeting in
                opened.append(meeting)
                return windowOpens
            },
            copyMarkdown: { [unowned self] meeting in
                copied.append(meeting)
                return true
            })
    }

    func run(
        _ name: String, _ arguments: [String: Any] = [:], host: any VoiceToolHost
    ) async throws -> VoiceToolOutcome {
        let json = String(
            decoding: try JSONSerialization.data(withJSONObject: arguments), as: UTF8.self)
        return await VoiceMeetingReading.$override.withValue(reading) {
            await VoiceToolExecutor.run(name: name, argumentsJSON: json, host: host)
        }
    }

    func seed() async throws {
        let start = Date(timeIntervalSince1970: 1_795_428_900)
        let made = try await store.create(title: "Budget review", startDate: start)
        let turns: [MeetingTurn] = (1...45).map { number in
            MeetingTurn(
                id: MeetingTurnID(number), track: number.isMultiple(of: 2) ? .them : .me,
                speaker: number.isMultiple(of: 2) ? .speaker(1) : .me,
                start: Double(number) * 10, end: Double(number) * 10 + 5,
                text: number == 7 ? "We agreed the \(Self.marker) plan" : Self.longTurn)
        }
        var version = try await store.appendTurns(
            turns, to: made.id, expectedVersion: made.version)
        version = try await store.setState(.ready, of: made.id, expectedVersion: version)
        ready = try await store.summary(of: made.id)

        let other = try await store.create(
            title: "Pelican draft", startDate: start.addingTimeInterval(3_600))
        version = try await store.appendTurns(
            [
                MeetingTurn(
                    id: MeetingTurnID(1), track: .me, speaker: .me, start: 1, end: 2,
                    text: "secret plan")
            ], to: other.id, expectedVersion: other.version)
        _ = try await store.setState(.processing, of: other.id, expectedVersion: version)
        processing = try await store.summary(of: other.id)
    }

    func remove() {
        try? FileManager.default.removeItem(at: base)
    }
}

@MainActor
private func object(_ outcome: VoiceToolOutcome) throws -> [String: Any] {
    try #require(
        try JSONSerialization.jsonObject(with: Data(outcome.output.utf8)) as? [String: Any])
}

@MainActor
private func errorCode(_ outcome: VoiceToolOutcome) throws -> String? {
    try object(outcome)["error"] as? String
}

// MARK: Gate

@MainActor
@Suite("Voice reads meetings: the gate")
struct VoiceMeetingReadingGateTests {
    private func arguments(for name: String, meeting: MeetingID) -> [String: Any] {
        switch name {
        case VoiceMeetingTools.findName: ["query": "budget", "limit": 3]
        case VoiceMeetingTools.askName: ["meeting": meeting.uuidString, "question": "Who owns it?"]
        case VoiceMeetingTools.speakerNameName:
            ["meeting": meeting.uuidString, "speaker": "Speaker 1", "name": "Priya"]
        default: ["meeting": meeting.uuidString]
        }
    }

    @Test(
        "Switch off: each of the six tools gives one fixed text, and nothing else runs",
        arguments: VoiceMeetingTools.readingNames)
    func switchOff(name: String) async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        let host = ReadingVoiceHost()
        let outcome = try await fixture.run(
            name, arguments(for: name, meeting: fixture.ready.id), host: host)

        #expect(outcome.isError)
        #expect(try errorCode(outcome) == "meetings_voice_off")
        #expect(try object(outcome)["message"] as? String == VoiceMeetingTools.voiceOffMessage)
        #expect(
            VoiceMeetingTools.voiceOffMessage.contains(
                "Allow Voice to read your meetings"))
        // Nothing reached the library, the session, the window or the card.
        #expect(fixture.storeCalls == 0)
        #expect(fixture.sessionCalls == 0)
        #expect(fixture.opened.isEmpty)
        #expect(fixture.copied.isEmpty)
        #expect(host.requests.isEmpty)
        #expect(fixture.session.askDrafts.isEmpty)
        // No title, no date, no id, no text, no count in the reply or the line.
        let visible = outcome.output + (outcome.message ?? "") + outcome.summary
        for secret in [
            "Budget", "Pelican", ReadingFixture.marker, fixture.ready.id.uuidString, "2026",
        ] {
            #expect(!visible.contains(secret), Comment(rawValue: secret))
        }
    }

    @Test("The switch is read at each call: off, on, off gives refused, served, refused")
    func readAtEachCall() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        let host = ReadingVoiceHost()

        fixture.voice = .off
        let first = try await fixture.run("meeting_find", host: host)
        #expect(try errorCode(first) == "meetings_voice_off")
        #expect(fixture.storeCalls == 0)

        fixture.voice = .on
        let second = try await fixture.run("meeting_find", host: host)
        #expect(!second.isError)
        #expect(fixture.storeCalls > 0)
        let calls = fixture.storeCalls

        fixture.voice = .off
        let third = try await fixture.run("meeting_find", host: host)
        #expect(try errorCode(third) == "meetings_voice_off")
        #expect(fixture.storeCalls == calls)
    }

    @Test("A switch that turns off while the name card waits refuses the write")
    func switchOffDuringCard() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()
        host.answer = .allowOnce
        // The card answer arrives, then the switch is off at the write.
        let outcome = await VoiceMeetingReading.$override.withValue(
            VoiceMeetingReading(
                // On at the gate (no card yet), off after the card.
                voiceAccess: { host.requests.isEmpty ? .on : .off },
                store: { fixture.store }, session: { fixture.session },
                openMeeting: { _ in true }, copyMarkdown: { _ in true })
        ) {
            await VoiceToolExecutor.run(
                name: "meeting_speaker_name",
                argumentsJSON:
                    #"{"meeting":"\#(fixture.ready.id.uuidString)","speaker":"Speaker 1","name":"Priya"}"#,
                host: host)
        }
        #expect(try errorCode(outcome) == "meetings_voice_off")
        #expect(host.requests.count == 1)
        let names = try await fixture.store.speakerNames(of: fixture.ready.id)
        #expect(names.isEmpty)
    }

    @Test("Voice on and agent off: voice is served, and the agent service still refuses")
    func independentFromAgentSwitch() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let outcome = try await fixture.run("meeting_find", host: ReadingVoiceHost())
        #expect(!outcome.isError)

        let agentService = MeetingAgentToolService(
            access: { .off }, store: { [store = fixture.store] in store })
        let call = try CanvasAgentToolCall.parse(tool: "meeting_search", arguments: [:])
        let response = await agentService.perform(call)
        #expect(response.error == MeetingAgentAccessGate.refusalMessage)
    }

    @Test("The board meeting tools stay refused for voice, even with the switch on")
    func boardToolsStayRefused() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()
        for name in ["meeting_access", "meeting_search", "meeting_read"] {
            let outcome = try await fixture.run(
                name, ["meeting_id": fixture.ready.id.uuidString], host: host)
            #expect(outcome.isError, Comment(rawValue: name))
        }
        #expect(fixture.storeCalls == 0)
    }
}

// MARK: Find and text

@MainActor
@Suite("Voice reads meetings: find and text")
struct VoiceMeetingReadingTextTests {
    @Test("Find gives titles and dates of ready meetings only, with no text and no snippet")
    func findListsTitlesAndDates() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()

        let list = try await fixture.run("meeting_find", host: host)
        let items = try #require(try object(list)["meetings"] as? [[String: Any]])
        #expect(items.count == 1)
        #expect(items.first?["title"] as? String == "Budget review")
        #expect(items.first?["meeting"] as? String == fixture.ready.id.uuidString)
        #expect(items.first?["date"] as? String != nil)
        #expect(!list.output.contains("Pelican"))

        let search = try await fixture.run("meeting_find", ["query": "agreed"], host: host)
        let hits = try #require(try object(search)["meetings"] as? [[String: Any]])
        #expect(hits.count == 1)
        #expect(Set(hits[0].keys) == ["meeting", "title", "date"])
        #expect(!search.output.contains(ReadingFixture.marker))
    }

    @Test("Find takes at most 10 meetings and a query of at most 200 characters")
    func findBounds() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        let start = Date(timeIntervalSince1970: 1_795_000_000)
        for number in 0..<14 {
            let made = try await fixture.store.create(
                title: "Standup \(number)", startDate: start.addingTimeInterval(Double(number)))
            try await fixture.store.setState(.ready, of: made.id, expectedVersion: made.version)
        }
        fixture.voice = .on
        let host = ReadingVoiceHost()
        let many = try await fixture.run("meeting_find", ["limit": 50], host: host)
        #expect(try #require(try object(many)["meetings"] as? [Any]).count == 10)
        let one = try await fixture.run("meeting_find", ["limit": 1], host: host)
        #expect(try #require(try object(one)["meetings"] as? [Any]).count == 1)
        let tooLong = try await fixture.run(
            "meeting_find", ["query": String(repeating: "a", count: 201)], host: host)
        #expect(try errorCode(tooLong) == "invalid_arguments")
    }

    @Test("Text gives at most 6,000 characters, says more, and the part reads on to the end")
    func textInParts() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()
        let meeting = fixture.ready.id.uuidString

        var seenTurns = 0
        var part: String?
        var replies = 0
        while replies < 20 {
            replies += 1
            var arguments: [String: Any] = ["meeting": meeting]
            if let part { arguments["part"] = part }
            let outcome = try await fixture.run("meeting_text", arguments, host: host)
            #expect(!outcome.isError)
            let reply = try object(outcome)
            let turns = try #require(reply["turns"] as? [[String: Any]])
            let characters = turns.compactMap { $0["text"] as? String }.reduce(0) { $0 + $1.count }
            #expect(characters <= VoiceMeetingTools.textLimit)
            seenTurns += turns.count
            #expect(reply["title"] as? String == "Budget review")
            if reply["more"] as? Bool == true {
                part = try #require(reply["part"] as? String)
            } else {
                #expect(reply["part"] == nil)
                break
            }
        }
        #expect(seenTurns == 45)
        #expect(replies > 1)
    }

    @Test("A bad meeting value, a processing meeting and an unknown meeting say no such meeting")
    func noMeeting() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()
        for value in ["not-a-uuid", fixture.processing.id.uuidString, UUID().uuidString, ""] {
            let outcome = try await fixture.run("meeting_text", ["meeting": value], host: host)
            #expect(try errorCode(outcome) == "no_meeting", Comment(rawValue: value))
        }
        let badPart = try await fixture.run(
            "meeting_text", ["meeting": fixture.ready.id.uuidString, "part": "zzz"], host: host)
        #expect(try errorCode(badPart) == "invalid_arguments")
    }

    @Test("A store that throws gives one fixed text with no path, for each tool")
    func storeErrorsHoldNoPath() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        fixture.voice = .on
        fixture.storeOverride = ThrowingStore()
        let host = ReadingVoiceHost()
        let meeting = UUID().uuidString
        let calls: [(String, [String: Any])] = [
            ("meeting_find", [:]), ("meeting_find", ["query": "x"]),
            ("meeting_text", ["meeting": meeting]), ("meeting_show", ["meeting": meeting]),
            ("meeting_ask", ["meeting": meeting, "question": "Why?"]),
            ("meeting_copy", ["meeting": meeting]),
            (
                "meeting_speaker_name",
                ["meeting": meeting, "speaker": "Speaker 1", "name": "Priya"]
            ),
        ]
        for (name, arguments) in calls {
            let outcome = try await fixture.run(name, arguments, host: host)
            #expect(outcome.isError, Comment(rawValue: name))
            let visible = outcome.output + (outcome.message ?? "")
            #expect(!visible.contains("/Users"), Comment(rawValue: name))
            #expect(!visible.contains("secret-path"), Comment(rawValue: name))
            #expect(
                try errorCode(outcome) == "read_failed", Comment(rawValue: "\(name) \(visible)"))
        }
        #expect(fixture.opened.isEmpty)
        #expect(host.requests.isEmpty)
    }
}

// MARK: Show, ask, copy, speaker name

@MainActor
@Suite("Voice reads meetings: show, ask, copy and speaker name")
struct VoiceMeetingReadingActionTests {
    @Test("Show opens the window on the meeting and replies with a fixed text")
    func show() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let outcome = try await fixture.run(
            "meeting_show", ["meeting": fixture.ready.id.uuidString], host: ReadingVoiceHost())
        #expect(!outcome.isError)
        #expect(fixture.opened == [fixture.ready.id])
        #expect(!outcome.output.contains("Budget"))

        fixture.windowOpens = false
        let refused = try await fixture.run(
            "meeting_show", ["meeting": fixture.ready.id.uuidString], host: ReadingVoiceHost())
        #expect(try errorCode(refused) == "meetings_unavailable")
    }

    @Test("Ask fills the Ask box draft, opens the meeting, and starts no agent run")
    func ask() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let outcome = try await fixture.run(
            "meeting_ask",
            ["meeting": fixture.ready.id.uuidString, "question": "  Who owns\nthe follow-ups?  "],
            host: ReadingVoiceHost())
        #expect(!outcome.isError)
        #expect(try object(outcome)["message"] as? String == VoiceMeetingTools.askFilledMessage)
        #expect(fixture.session.askDrafts[fixture.ready.id] == "Who owns the follow-ups?")
        #expect(fixture.opened == [fixture.ready.id])
        #expect(fixture.summaryRuns == 0)
        #expect(fixture.session.agentRuns.isEmpty)

        // The view takes the draft once.
        #expect(fixture.session.takeAskDraft(fixture.ready.id) == "Who owns the follow-ups?")
        #expect(fixture.session.takeAskDraft(fixture.ready.id) == nil)
    }

    @Test("Ask refuses an empty or long question and a window that cannot open")
    func askRefusals() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()
        let meeting = fixture.ready.id.uuidString
        for question in ["", "   ", String(repeating: "q", count: 501)] {
            let outcome = try await fixture.run(
                "meeting_ask", ["meeting": meeting, "question": question], host: host)
            #expect(try errorCode(outcome) == "invalid_arguments")
        }
        fixture.windowOpens = false
        let closed = try await fixture.run(
            "meeting_ask", ["meeting": meeting, "question": "Why?"], host: host)
        #expect(try errorCode(closed) == "meetings_unavailable")
        #expect(fixture.session.askDrafts.isEmpty)
        #expect(fixture.summaryRuns == 0)
    }

    @Test("A deleted meeting loses its waiting question")
    func deleteClearsDraft() async throws {
        let session = MeetingsSessionModel()
        let meeting = MeetingID()
        session.setAskDraft("Why?", for: meeting)
        session.deleteMeeting(meeting)
        #expect(session.askDrafts.isEmpty)
    }

    @Test("The ask box takes the voice question only when it is empty, and never sends")
    func detailModelAdopts() async throws {
        let fixture = try await MeetingDetailFixture.make()
        defer { fixture.remove() }
        let model = fixture.makeModel(runner: nil)
        model.adoptVoiceDraft(nil)
        #expect(model.draft.isEmpty)
        model.adoptVoiceDraft("Who owns it?")
        #expect(model.draft == "Who owns it?")
        #expect(model.pendingQuestion == nil)
        #expect(model.askState == .idle)
        // The user's own text stays.
        model.draft = "my own words"
        model.adoptVoiceDraft("Another question?")
        #expect(model.draft == "my own words")
    }

    @Test("Copy puts the Markdown of a ready meeting on the clipboard through one call")
    func copy() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()
        let outcome = try await fixture.run(
            "meeting_copy", ["meeting": fixture.ready.id.uuidString], host: host)
        #expect(!outcome.isError)
        #expect(fixture.copied == [fixture.ready.id])
        #expect(!outcome.output.contains("Budget"))
        #expect(!outcome.output.contains(ReadingFixture.marker))

        let notReady = try await fixture.run(
            "meeting_copy", ["meeting": fixture.processing.id.uuidString], host: host)
        #expect(try errorCode(notReady) == "no_meeting")
        #expect(fixture.copied == [fixture.ready.id])
    }

    @Test("Speaker name: a card each time with no session grant; Allow renames once")
    func speakerNameAllowed() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()
        let outcome = try await fixture.run(
            "meeting_speaker_name",
            [
                "meeting": fixture.ready.id.uuidString, "speaker": "speaker 1",
                "name": "  Priya  ",
            ], host: host)
        #expect(!outcome.isError)
        let request = try #require(host.requests.first)
        #expect(host.requests.count == 1)
        #expect(request.toolName == "meeting_speaker_name")
        #expect(request.tool == nil)
        #expect(!request.offersSessionGrant)
        #expect(request.summary.contains("Meeting: Budget review"))
        #expect(request.summary.contains("Speaker 1 becomes Priya"))
        let names = try await fixture.store.speakerNames(of: fixture.ready.id)
        #expect(names == [.speaker(1): "Priya"])

        // A second call shows a second card.
        _ = try await fixture.run(
            "meeting_speaker_name",
            ["meeting": fixture.ready.id.uuidString, "speaker": "Priya", "name": "Pri"],
            host: host)
        #expect(host.requests.count == 2)
        let renamed = try await fixture.store.speakerNames(of: fixture.ready.id)
        #expect(renamed == [.speaker(1): "Pri"])
    }

    @Test("Speaker name: Cancel, timeout and no window change nothing")
    func speakerNameRefused() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()
        let arguments: [String: Any] = [
            "meeting": fixture.ready.id.uuidString, "speaker": "Speaker 1", "name": "Priya",
        ]
        for (answer, code) in [
            (VoiceConfirmAnswer.cancel, "cancelled"), (.timedOut, "confirm_timeout"),
            (.busy, "confirm_busy"), (.noWindow, "no_window"),
        ] {
            host.answer = answer
            let outcome = try await fixture.run("meeting_speaker_name", arguments, host: host)
            #expect(try errorCode(outcome) == code, Comment(rawValue: code))
        }
        let names = try await fixture.store.speakerNames(of: fixture.ready.id)
        #expect(names.isEmpty)
        #expect(host.requests.count == 4)
    }

    @Test("Speaker name refuses Me, a long name and an empty name before any card")
    func speakerNameArguments() async throws {
        let fixture = ReadingFixture()
        defer { fixture.remove() }
        try await fixture.seed()
        fixture.voice = .on
        let host = ReadingVoiceHost()
        let meeting = fixture.ready.id.uuidString
        let bad: [[String: Any]] = [
            ["meeting": meeting, "speaker": "Me", "name": "Priya"],
            [
                "meeting": meeting, "speaker": "Speaker 1",
                "name": String(repeating: "n", count: 61),
            ],
            ["meeting": meeting, "speaker": "Speaker 1", "name": "  "],
            ["meeting": meeting, "speaker": "Nobody", "name": "Priya"],
            ["meeting": meeting, "name": "Priya"],
        ]
        for arguments in bad {
            let outcome = try await fixture.run("meeting_speaker_name", arguments, host: host)
            #expect(
                try errorCode(outcome) == "invalid_arguments", Comment(rawValue: "\(arguments)"))
        }
        #expect(host.requests.isEmpty)
    }
}
