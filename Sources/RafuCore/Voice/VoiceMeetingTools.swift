import Foundation

/// The voice tools for Meetings control: open the Meetings window, say the
/// recording state, and start, stop, pause or resume a recording. They are
/// app tools, not board tools; the voice decision record (ADR 0035) lets voice
/// run them. They follow no Agent control setting: starting a recording always
/// shows a Confirm card with no session grant, and the other actions run at
/// once.
///
/// Voice reads no meeting. No reply here holds a title, a count, a date or
/// text of a meeting; each reply is built from fixed words. Do not name a tool
/// like a hidden board tool (`VoiceAppToolAreas.reservedNames`): `meeting_read`
/// and `meeting_search` stay refused. The runner is
/// `VoiceToolExecutor.runMeetingTool`.
public nonisolated enum VoiceMeetingTools {
    public static let openName = "meetings_open"
    public static let statusName = "meetings_status"
    public static let recordName = "meeting_record"

    /// The values of the `action` argument of `meeting_record`.
    public enum Action: String, CaseIterable, Sendable {
        case start, stop, pause, resume
    }

    public static let area = VoiceToolArea(
        id: "meetings",
        tools: [
            VoiceToolSchema.tool(
                openName,
                "Open the Meetings window. It shows no meeting to you; the user reads it."),
            VoiceToolSchema.tool(
                statusName,
                "Say whether a meeting recording is running: not_recording, starting, recording, paused, stopping or problem. It never names a meeting."
            ),
            VoiceToolSchema.tool(
                recordName,
                "Start, stop, pause or resume the meeting recording. Start shows a Confirm card that the user must allow, and the voice session closes when the recording starts.",
                [
                    "action": VoiceToolSchema.property(
                        "string", "What to do with the recording.",
                        ["enum": .array(Action.allCases.map { .string($0.rawValue) })])
                ], required: ["action"]),
        ],
        risks: [openName: .read, statusName: .read, recordName: .sensitive],
        personaRules: """
            Meetings: meetings_open opens the Meetings window. meetings_status says if a \
            recording runs. meeting_record with action start, stop, pause or resume controls it. \
            Start shows a Confirm card that the user must allow; do not call voice_confirm in the \
            same turn. The voice session closes when a recording starts, so say nothing after \
            you call start. You cannot read or name a meeting; send the user to the Meetings \
            window for that.
            """)

    // MARK: Fixed words

    /// The state word of the recorder. Never holds a meeting value.
    public static func stateWord(_ state: MeetingRecorderState) -> String {
        switch state {
        case .idle: "not_recording"
        case .starting: "starting"
        case .recording: "recording"
        case .paused: "paused"
        case .stopping: "stopping"
        case .problem: "problem"
        }
    }

    public static let macOSMessage = "Meetings needs macOS 26."
    public static let unavailableMessage = "Meetings is not available now."
    public static let windowUnavailableMessage = "The Meetings window cannot open now."
    public static let notRecordingMessage = "No meeting is recording."
    public static let alreadyPausedMessage = "The recording is already paused."
    public static let notPausedMessage = "The recording is not paused."
    public static let noWindowMessage =
        "I opened Meetings. Select Start Recording there."
    public static let startTitle = "Start a meeting recording?"
    public static let startSummary = [
        "Rafu records your microphone and the call audio on this Mac.",
        "The voice session closes when the recording starts.",
    ]

    // MARK: Replies

    /// `{"ok":true}` with one fixed message.
    public static func okReply(_ message: String) -> String {
        VoiceJSON.object(["ok": .bool(true), "message": .string(message)]).jsonString()
    }

    /// `{"ok":true,"state":"…"}`.
    public static func stateReply(_ state: MeetingRecorderState?) -> String {
        let word = state.map(stateWord) ?? stateWord(.idle)
        return VoiceJSON.object(["ok": .bool(true), "state": .string(word)]).jsonString()
    }
}
