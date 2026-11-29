import Foundation

/// The voice tools for Meetings control (open the Meetings window, start and
/// stop a recording, say the recording status). Empty on purpose: this file is
/// the place where the Meetings voice package adds its tools without an edit
/// to the shared voice files. Each tool here needs the user's answer to the
/// open question "may voice do actions that are not board tools?", which
/// amends the decision record about voice (ADR 0035). Voice must not read
/// meetings in version 1; do not name a tool like a hidden board tool
/// (`VoiceAppToolAreas.reservedNames`). The runner is
/// `VoiceToolExecutor.runMeetingTool`.
public nonisolated enum VoiceMeetingTools {
    public static let area = VoiceToolArea(
        id: "meetings", tools: [], risks: [:], personaRules: nil)
}
