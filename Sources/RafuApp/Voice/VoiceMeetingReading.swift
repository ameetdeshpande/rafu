import Foundation
import RafuCore

/// How voice reaches the meeting library. One small value of closures, so
/// tests need no Meetings feature. Each closure after `voiceAccess` is called
/// only after the gate passed: with the voice switch off the Meetings feature
/// is never made.
struct VoiceMeetingReading: Sendable {
    /// Settings ▸ Meetings ▸ "Allow Voice to read your meetings". Read at each
    /// call, never cached.
    var voiceAccess: @MainActor @Sendable () -> MeetingVoiceAccess
    /// The library. Makes the feature when needed; nil when Meetings is not
    /// available on this Mac.
    var store: @MainActor @Sendable () -> (any MeetingStoring)?
    /// The session model, for the Ask hand-over and the library revision.
    var session: @MainActor @Sendable () -> MeetingsSessionModel?
    /// Opens the Meetings window on one meeting; false when no window action
    /// is known yet.
    var openMeeting: @MainActor @Sendable (MeetingID) -> Bool
    /// Puts the Markdown of one meeting on the clipboard.
    var copyMarkdown: @MainActor @Sendable (MeetingID) async -> Bool

    static let live = VoiceMeetingReading(
        voiceAccess: { UserDefaultsMeetingPreferences().voiceAccess() },
        store: {
            let feature = MeetingsFeatureFactory.shared.resolve()
            return feature.availability.isAvailable ? feature.store : nil
        },
        session: { MeetingsFeatureFactory.shared.feature?.session },
        openMeeting: { MeetingsWindowOpener.shared.open(selecting: $0) },
        copyMarkdown: { meeting in
            guard let feature = MeetingsFeatureFactory.shared.feature else { return false }
            return await MeetingExportActions.copyMarkdown(of: meeting, using: feature)
        })

    /// Tests set this for one task tree instead of touching the shared factory.
    @TaskLocal static var override: VoiceMeetingReading?

    static var current: VoiceMeetingReading { override ?? .live }
}

/// The runners of the six meeting tools that read or change a meeting
/// (`VoiceMeetingTools.readingNames`).
///
/// The first line of each runner reads the voice switch now. With it off the
/// answer is one fixed text that names the switch: no title, no count, no
/// date, no text, and the Meetings feature is not made. A library error text
/// never reaches voice (it can hold a path): each failure is a fixed text.
/// Voice never starts a hidden agent run: `meeting_ask` only fills the Ask box.
extension VoiceToolExecutor {
    static func runMeetingReadingTool(
        _ name: String, arguments: [String: Any], host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        let reading = VoiceMeetingReading.current
        // The gate: nothing else runs, and nothing asks for the store.
        guard reading.voiceAccess() == .on else { return voiceOff() }
        switch name {
        case VoiceMeetingTools.findName: return await meetingFind(arguments, reading: reading)
        case VoiceMeetingTools.textName: return await meetingText(arguments, reading: reading)
        case VoiceMeetingTools.showName: return await meetingShow(arguments, reading: reading)
        case VoiceMeetingTools.askName: return await meetingAsk(arguments, reading: reading)
        case VoiceMeetingTools.copyName: return await meetingCopy(arguments, reading: reading)
        case VoiceMeetingTools.speakerNameName:
            return await meetingSpeakerName(arguments, reading: reading, host: host)
        default: return failure("unknown_tool", unknownToolMessage)
        }
    }

    private static func voiceOff() -> VoiceToolOutcome {
        failure(VoiceMeetingTools.voiceOffCode, VoiceMeetingTools.voiceOffMessage)
    }

    // MARK: Find and text

    private static func meetingFind(
        _ arguments: [String: Any], reading: VoiceMeetingReading
    ) async -> VoiceToolOutcome {
        var query: String?
        if let raw = textArgument(arguments["query"]) {
            guard raw.count <= VoiceMeetingTools.queryLimit else {
                return failure("invalid_arguments", "query is too long.")
            }
            query = raw
        }
        let limit = min(
            max(
                integerArgument(arguments["limit"]) ?? VoiceMeetingTools.findDefaultLimit,
                VoiceMeetingTools.findLimits.lowerBound),
            VoiceMeetingTools.findLimits.upperBound)
        var call: [String: Any] = ["limit": limit]
        if let query { call["query"] = query }
        let response: CanvasBridgeResponse
        switch await callService("meeting_search", call, reading: reading) {
        case .failure(let failed): return failed.outcome
        case .success(let value): response = value
        }
        guard let reply = response.toolResult?.meeting else {
            return failure("read_failed", VoiceMeetingTools.readFailedMessage)
        }
        var items: [VoiceJSON] = []
        var seen = Set<String>()
        for meeting in reply.meetings ?? [] where items.count < limit {
            guard seen.insert(meeting.meetingID).inserted else { continue }
            items.append(
                .object([
                    "meeting": .string(meeting.meetingID), "title": .string(meeting.title),
                    "date": .string(meeting.date), "minutes": .integer(meeting.minutes),
                ]))
        }
        // A hit has a snippet of meeting text. Voice gets the title and the
        // date only; `meeting_text` reads the text.
        for hit in reply.hits ?? [] where items.count < limit {
            guard seen.insert(hit.meetingID).inserted else { continue }
            items.append(
                .object([
                    "meeting": .string(hit.meetingID), "title": .string(hit.title),
                    "date": .string(hit.date),
                ]))
        }
        var object: [String: VoiceJSON] = ["ok": .bool(true), "meetings": .array(items)]
        if items.isEmpty, let message = reply.message { object["message"] = .string(message) }
        return VoiceToolOutcome(
            output: VoiceJSON.object(object).jsonString(), summary: "found")
    }

    private static func meetingText(
        _ arguments: [String: Any], reading: VoiceMeetingReading
    ) async -> VoiceToolOutcome {
        guard let meeting = meetingArgument(arguments) else { return invalidMeeting() }
        var call: [String: Any] = [
            "meeting_id": meeting.uuidString, "limit": MeetingAgentToolLimits.defaultReadLimit,
        ]
        if let part = textArgument(arguments["part"]) { call["after"] = part }
        let response: CanvasBridgeResponse
        switch await callService("meeting_read", call, reading: reading) {
        case .failure(let failed): return failed.outcome
        case .success(let value): response = value
        }
        guard let reply = response.toolResult?.meeting else {
            return failure("read_failed", VoiceMeetingTools.readFailedMessage)
        }
        return VoiceToolOutcome(output: textReply(reply), summary: "read")
    }

    /// The text reply: at most `textLimit` characters of meeting text. A longer
    /// page is cut at the end of a turn; `more` is true and `part` is the last
    /// turn that was sent, to read on after it.
    static func textReply(_ reply: MeetingAgentToolReply) -> String {
        var kept: [VoiceJSON] = []
        var characters = 0
        var lastKeptID: String?
        var isCut = false
        for turn in reply.turns ?? [] {
            let size = turn.text.count
            if !kept.isEmpty, characters + size > VoiceMeetingTools.textLimit {
                isCut = true
                break
            }
            characters += size
            kept.append(
                .object([
                    "time": .string(turn.time), "speaker": .string(turn.speaker),
                    "text": .string(turn.text),
                ]))
            lastKeptID = turn.id
        }
        var object: [String: VoiceJSON] = [
            "ok": .bool(true), "title": .string(reply.title ?? ""),
            "date": .string(reply.date ?? ""), "minutes": .integer(reply.minutes ?? 0),
            "speakers": .array((reply.speakers ?? []).map { .string($0) }),
            "turns": .array(kept),
        ]
        let hasMore = isCut || reply.nextAfter != nil
        object["more"] = .bool(hasMore)
        if hasMore, let part = isCut ? lastKeptID : reply.nextAfter {
            object["part"] = .string(part)
        }
        return VoiceJSON.object(object).jsonString()
    }

    /// One call of the bounded search or read of the agent tools, with its
    /// own switch already passed. Maps each failure to a fixed voice text.
    private static func callService(
        _ tool: String, _ arguments: [String: Any], reading: VoiceMeetingReading
    ) async -> Result<CanvasBridgeResponse, FixedFailure> {
        let call: CanvasAgentToolCall
        do {
            call = try CanvasAgentToolCall.parse(tool: tool, arguments: arguments)
        } catch {
            return .failure(
                FixedFailure(failure("invalid_arguments", "The arguments are not valid.")))
        }
        // The gate of voice passed: this service has no switch of its own to
        // check, so its agent switch is not read and not needed.
        let service = MeetingAgentToolService(access: { .on }, store: { reading.store() })
        let response = await service.perform(call)
        if let error = response.error { return .failure(FixedFailure(mapped(error))) }
        return .success(response)
    }

    /// Wraps an outcome so it can be the failure side of a `Result`.
    struct FixedFailure: Error {
        let outcome: VoiceToolOutcome
        init(_ outcome: VoiceToolOutcome) { self.outcome = outcome }
    }

    private static func mapped(_ error: String) -> VoiceToolOutcome {
        switch error {
        case MeetingAgentAccessGate.noSuchMeetingMessage:
            failure("no_meeting", VoiceMeetingTools.noMeetingMessage)
        case MeetingAgentAccessGate.unavailableMessage:
            failure("meetings_unavailable", VoiceMeetingTools.meetingsUnavailableMessage)
        case MeetingAgentAccessGate.readFailedMessage:
            failure("read_failed", VoiceMeetingTools.readFailedMessage)
        default: failure("invalid_arguments", "The arguments are not valid.")
        }
    }

    // MARK: Show, ask, copy

    private static func meetingShow(
        _ arguments: [String: Any], reading: VoiceMeetingReading
    ) async -> VoiceToolOutcome {
        guard let meeting = meetingArgument(arguments) else { return invalidMeeting() }
        switch await readySummary(of: meeting, readyOnly: false, reading: reading) {
        case .failure(let failure): return failure.outcome
        case .success: break
        }
        guard reading.openMeeting(meeting) else {
            return failure("meetings_unavailable", VoiceMeetingTools.windowUnavailableMessage)
        }
        return VoiceToolOutcome(
            output: VoiceMeetingTools.okReply(VoiceMeetingTools.shownMessage), summary: "shown")
    }

    private static func meetingAsk(
        _ arguments: [String: Any], reading: VoiceMeetingReading
    ) async -> VoiceToolOutcome {
        guard let meeting = meetingArgument(arguments) else { return invalidMeeting() }
        guard let raw = textArgument(arguments["question"]) else {
            return failure("invalid_arguments", "question is needed.")
        }
        let question = oneLine(raw)
        guard !question.isEmpty, question.count <= VoiceMeetingTools.questionLimit else {
            return failure("invalid_arguments", "question must have 1 to 500 characters.")
        }
        switch await readySummary(of: meeting, readyOnly: true, reading: reading) {
        case .failure(let failure): return failure.outcome
        case .success: break
        }
        guard let session = reading.session() else {
            return failure("meetings_unavailable", VoiceMeetingTools.meetingsUnavailableMessage)
        }
        // The question waits in memory for the view of that meeting. The user
        // presses Ask; no agent starts here.
        session.setAskDraft(question, for: meeting)
        guard reading.openMeeting(meeting) else {
            _ = session.takeAskDraft(meeting)
            return failure("meetings_unavailable", VoiceMeetingTools.windowUnavailableMessage)
        }
        return VoiceToolOutcome(
            output: VoiceMeetingTools.okReply(VoiceMeetingTools.askFilledMessage),
            summary: "question set")
    }

    private static func meetingCopy(
        _ arguments: [String: Any], reading: VoiceMeetingReading
    ) async -> VoiceToolOutcome {
        guard let meeting = meetingArgument(arguments) else { return invalidMeeting() }
        switch await readySummary(of: meeting, readyOnly: true, reading: reading) {
        case .failure(let failure): return failure.outcome
        case .success: break
        }
        guard await reading.copyMarkdown(meeting) else {
            return failure("read_failed", VoiceMeetingTools.readFailedMessage)
        }
        return VoiceToolOutcome(
            output: VoiceMeetingTools.okReply(VoiceMeetingTools.copiedMessage), summary: "copied")
    }

    // MARK: Speaker name

    /// Always a Confirm card with no session grant: the name is stored in the
    /// meeting. Cancel changes nothing.
    private static func meetingSpeakerName(
        _ arguments: [String: Any], reading: VoiceMeetingReading, host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        guard let meeting = meetingArgument(arguments) else { return invalidMeeting() }
        guard let rawSpeaker = textArgument(arguments["speaker"]),
            let rawName = textArgument(arguments["name"])
        else { return failure("invalid_arguments", "speaker and name are needed.") }
        let name = oneLine(rawName)
        guard !name.isEmpty, name.count <= VoiceMeetingTools.speakerNameLimit else {
            return failure("invalid_arguments", "name must have 1 to 60 characters.")
        }
        let summary: MeetingSummaryRecord
        switch await readySummary(of: meeting, readyOnly: true, reading: reading) {
        case .failure(let failure): return failure.outcome
        case .success(let value): summary = value
        }
        guard let store = reading.store() else {
            return failure("meetings_unavailable", VoiceMeetingTools.meetingsUnavailableMessage)
        }
        guard let label = await speakerLabel(rawSpeaker, in: meeting, store: store) else {
            return failure(
                "invalid_arguments", "speaker must be Them or a speaker such as Speaker 2.")
        }
        let shown = MeetingSpeakerNames.defaultName(for: label)
        let title = MeetingAgentToolReplies.cleanLine(
            summary.title, limit: MeetingAgentToolLimits.maximumTitleCharacters)
        let request = VoiceConfirmRequest(
            appTool: VoiceMeetingTools.speakerNameName, title: VoiceMeetingTools.speakerNameTitle,
            summary: [
                "Meeting: \(title)",
                "\(shown) becomes \(name)",
            ], isDestructive: false, offersSessionGrant: false)
        let answer = await host.confirm(request)
        if answer == .noWindow {
            // The card needs a workspace window; only Meetings may be open.
            _ = reading.openMeeting(meeting)
            return failure("no_window", VoiceMeetingTools.noWindowSpeakerMessage)
        }
        if let refusal = confirmRefusal(for: answer) {
            return failure(refusal.code, refusal.message)
        }
        // The switch may have moved while the card waited.
        guard reading.voiceAccess() == .on else { return voiceOff() }
        guard await rename(label, to: name, in: meeting, store: store) else {
            return failure("read_failed", VoiceMeetingTools.changedMessage)
        }
        reading.session()?.noteLibraryChanged()
        return VoiceToolOutcome(
            output: VoiceMeetingTools.okReply(VoiceMeetingTools.speakerNamedMessage),
            summary: "speaker named")
    }

    /// The store write with the version read again; one retry on a conflict
    /// (the same rule as the Meetings view).
    private static func rename(
        _ label: MeetingSpeakerLabel, to name: String, in meeting: MeetingID,
        store: any MeetingStoring
    ) async -> Bool {
        for attempt in 0..<2 {
            do {
                guard let current = try await store.summary(of: meeting) else { return false }
                try await store.renameSpeaker(
                    label, to: name, in: meeting, expectedVersion: current.version)
                return true
            } catch is MeetingVersionConflict where attempt == 0 {
                continue
            } catch {
                return false
            }
        }
        return false
    }

    /// "Speaker 2", "speaker-2" or "2" are `speaker(2)`; "Them" is `them`; a
    /// name the user already gave is the speaker that has it. "Me" is the
    /// user and cannot be renamed here.
    private static func speakerLabel(
        _ spoken: String, in meeting: MeetingID, store: any MeetingStoring
    ) async -> MeetingSpeakerLabel? {
        let word = spokenToken(spoken, separator: " ")
        if word == "them" { return .them }
        if word == "me" { return nil }
        for prefix in ["speaker ", "speaker-", "speaker_"] where word.hasPrefix(prefix) {
            if let number = Int(word.dropFirst(prefix.count)), number >= 0 {
                return .speaker(number)
            }
        }
        if let number = Int(word), number >= 0 { return .speaker(number) }
        guard
            let names = try? await (store as? any MeetingLibraryServicing)?.speakerNames(
                of: meeting)
        else { return nil }
        let matches = names.filter { $0.value.lowercased() == word && $0.key != .me }
        return matches.count == 1 ? matches.first?.key : nil
    }

    // MARK: Arguments

    /// The meeting value of `meeting_find`: a meeting id as text.
    private static func meetingArgument(_ arguments: [String: Any]) -> MeetingID? {
        textArgument(arguments["meeting"]).flatMap { MeetingID(uuidString: $0) }
    }

    private static func invalidMeeting() -> VoiceToolOutcome {
        failure("no_meeting", VoiceMeetingTools.noMeetingMessage)
    }

    /// A trimmed text, or nil for a missing, null or empty value (the voice
    /// backend fills optional fields with `""` or `null`).
    private static func textArgument(_ value: Any?) -> String? {
        guard let text = value as? String else { return nil }
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    private static func integerArgument(_ value: Any?) -> Int? {
        if let number = value as? Int { return number }
        if let number = value as? Double, number.isFinite { return Int(number.rounded()) }
        return nil
    }

    /// One line: each run of white space and each line break becomes one space.
    private static func oneLine(_ value: String) -> String {
        value.split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }

    /// The summary of a meeting from the store. An unknown meeting and (with
    /// `readyOnly`) a meeting that is not ready give the same text. A store
    /// error gives one fixed text.
    private static func readySummary(
        of meeting: MeetingID, readyOnly: Bool, reading: VoiceMeetingReading
    ) async -> Result<MeetingSummaryRecord, FixedFailure> {
        guard let store = reading.store() else {
            return .failure(
                FixedFailure(
                    failure(
                        "meetings_unavailable", VoiceMeetingTools.meetingsUnavailableMessage)))
        }
        do {
            guard let summary = try await store.summary(of: meeting),
                !readyOnly || summary.state == .ready
            else { return .failure(FixedFailure(invalidMeeting())) }
            return .success(summary)
        } catch {
            return .failure(
                FixedFailure(failure("read_failed", VoiceMeetingTools.readFailedMessage)))
        }
    }
}
