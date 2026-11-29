import Foundation
import RafuCore

/// How voice reaches Meetings. One small value of closures, so tests need no
/// Meetings feature. The live value uses the factory and the window opener
/// like the Dock menu (`RafuDockMenu.toggleRecording`): Stop and the state
/// read the existing feature and never make it; Start makes it.
struct VoiceMeetingControl: Sendable {
    /// True when this Mac can run Meetings (macOS 26 or later).
    var isSupported: @MainActor @Sendable () -> Bool
    /// The session of the feature, or nil when the feature is not made.
    var existingSession: @MainActor @Sendable () -> MeetingsSessionModel?
    /// Makes the feature when needed; nil when Meetings is not available.
    var resolveSession: @MainActor @Sendable () -> MeetingsSessionModel?
    /// Opens the Meetings window; false when no window action is known yet.
    var openWindow: @MainActor @Sendable () -> Bool

    static let live = VoiceMeetingControl(
        isSupported: { MeetingsFeatureFactory.shared.availability.isAvailable },
        existingSession: { MeetingsFeatureFactory.shared.feature?.session },
        resolveSession: {
            let factory = MeetingsFeatureFactory.shared
            guard factory.availability.isAvailable else { return nil }
            return factory.resolve().session
        },
        openWindow: { MeetingsWindowOpener.shared.open() })

    /// Tests set this for one task tree instead of touching the shared factory.
    @TaskLocal static var override: VoiceMeetingControl?

    static var current: VoiceMeetingControl { override ?? .live }
}

/// The one switch for "no voice session opens while a meeting records". The
/// voice engine uses voice processing, and the capture note says that with it
/// on, the call-audio tap gave no buffers. Meetings capture hand check 8 (the
/// voice key during a recording) decides this: set `isOn` to `false` when both
/// tracks stay good.
enum VoiceMeetingGuard {
    static let isOn = true

    /// True while a recording runs or is paused and the guard is on. Reads the
    /// existing feature only; it never makes it.
    static var blocksVoiceNow: Bool {
        isOn && (MeetingsFeatureFactory.shared.feature?.session.isRecordingOrPaused ?? false)
    }

    static let hint = "Voice is off while a meeting records."
}

/// A voice host that can close its own session. `VoiceToolHost` is closed, so
/// the runner asks the host through this protocol; a host that does not
/// conform (a test double) is skipped.
@MainActor
protocol VoiceRecordingHandoff: AnyObject {
    /// Closes the voice session and releases the microphone and speaker.
    func closeForRecording() async
}

extension VoiceSession: VoiceRecordingHandoff {
    /// The close waits for the server at most three seconds, not the default
    /// fifteen: the recording waits behind it.
    func closeForRecording() async {
        await close(reason: .user, closeTimeout: .seconds(3))
    }
}

/// The runner for the Meetings voice tools (`VoiceMeetingTools.area`). The
/// replies of the control tools are built from fixed words. The six reading
/// tools run in `VoiceMeetingReading.swift`, only with the voice switch on.
extension VoiceToolExecutor {
    static func runMeetingTool(
        _ name: String, arguments: [String: Any], host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        let control = VoiceMeetingControl.current
        switch name {
        case VoiceMeetingTools.openName: return meetingsOpen(control)
        case VoiceMeetingTools.statusName: return meetingsStatus(control)
        case VoiceMeetingTools.recordName:
            return await meetingRecord(arguments, control: control, host: host)
        case _ where VoiceMeetingTools.readingNames.contains(name):
            return await runMeetingReadingTool(name, arguments: arguments, host: host)
        default: return failure("unknown_tool", unknownToolMessage)
        }
    }

    // MARK: Open and status

    private static func meetingsOpen(_ control: VoiceMeetingControl) -> VoiceToolOutcome {
        guard control.isSupported() else {
            return failure("meetings_unavailable", VoiceMeetingTools.macOSMessage)
        }
        guard control.openWindow() else {
            return failure("meetings_unavailable", VoiceMeetingTools.windowUnavailableMessage)
        }
        return VoiceToolOutcome(
            output: VoiceMeetingTools.okReply("The Meetings window is open."), summary: "opened")
    }

    /// Reads the existing feature only. With none made, nothing records.
    private static func meetingsStatus(_ control: VoiceMeetingControl) -> VoiceToolOutcome {
        let state = control.existingSession()?.recorderState
        return VoiceToolOutcome(
            output: VoiceMeetingTools.stateReply(state),
            summary: VoiceMeetingTools.stateWord(state ?? .idle))
    }

    // MARK: Record

    private static func meetingRecord(
        _ arguments: [String: Any], control: VoiceMeetingControl, host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        guard let raw = arguments["action"] as? String,
            let action = VoiceMeetingTools.Action(rawValue: spokenToken(raw))
        else {
            return failure("invalid_arguments", "action must be start, stop, pause or resume.")
        }
        switch action {
        case .start: return await startRecording(control: control, host: host)
        case .stop, .pause, .resume: return changeRecording(action, control: control)
        }
    }

    /// Stop, pause and resume: no card. Each acts only in a state that allows
    /// it, on the existing feature.
    private static func changeRecording(
        _ action: VoiceMeetingTools.Action, control: VoiceMeetingControl
    ) -> VoiceToolOutcome {
        guard let session = control.existingSession(), session.isRecordingOrPaused else {
            return failure("not_recording", VoiceMeetingTools.notRecordingMessage)
        }
        let isPaused: Bool
        if case .paused = session.recorderState { isPaused = true } else { isPaused = false }
        switch action {
        case .pause:
            guard !isPaused else {
                return failure("wrong_state", VoiceMeetingTools.alreadyPausedMessage)
            }
            session.pause()
            return VoiceToolOutcome(
                output: VoiceMeetingTools.okReply("The recording pauses."), summary: "pause")
        case .resume:
            guard isPaused else {
                return failure("wrong_state", VoiceMeetingTools.notPausedMessage)
            }
            session.resume()
            return VoiceToolOutcome(
                output: VoiceMeetingTools.okReply("The recording resumes."), summary: "resume")
        default:
            session.stop()
            return VoiceToolOutcome(
                output: VoiceMeetingTools.okReply("The recording stops."), summary: "stop")
        }
    }

    /// Start always shows the Confirm card, with no session grant: the one
    /// user decision that the recording needs. After Allow the voice session
    /// closes (the voice engine and the call-audio tap may not share the audio
    /// hardware), then the recording starts. The closed session drops this
    /// result; the Meetings window shows the state.
    private static func startRecording(
        control: VoiceMeetingControl, host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        guard let session = control.resolveSession() else {
            return failure(
                "meetings_unavailable",
                control.isSupported()
                    ? VoiceMeetingTools.unavailableMessage : VoiceMeetingTools.macOSMessage)
        }
        if let refusal = cannotStart(session) { return refusal }
        let request = VoiceConfirmRequest(
            appTool: VoiceMeetingTools.recordName, title: VoiceMeetingTools.startTitle,
            summary: VoiceMeetingTools.startSummary, isDestructive: false,
            offersSessionGrant: false)
        let answer = await host.confirm(request)
        if answer == .noWindow {
            // The card needs a workspace window; only Meetings may be open.
            _ = control.openWindow()
            return failure("no_window", VoiceMeetingTools.noWindowMessage)
        }
        if let refusal = confirmRefusal(for: answer) {
            return failure(refusal.code, refusal.message)
        }
        // The state may have moved while the card waited.
        if let refusal = cannotStart(session) { return refusal }
        await (host as? any VoiceRecordingHandoff)?.closeForRecording()
        _ = control.openWindow()
        session.startRecording()
        return VoiceToolOutcome(
            output: VoiceMeetingTools.okReply("The recording starts."), summary: "start")
    }

    private static func cannotStart(_ session: MeetingsSessionModel) -> VoiceToolOutcome? {
        guard !session.canStartRecording else { return nil }
        let word = VoiceMeetingTools.stateWord(session.recorderState)
        return failure("cannot_start", "Meetings cannot start a recording now. State: \(word).")
    }
}
