import Foundation

/// The voice tools for answering agent requests from the Up next row. Empty on
/// purpose: this file is the place where the Up next voice package adds its
/// tools without an edit to the shared voice files. Each tool here needs the
/// user's answer to the open question "may voice do actions that are not board
/// tools?", which amends the decision record about voice (ADR 0035). The
/// runner is `VoiceToolExecutor.runRequestTool`.
public nonisolated enum VoiceRequestTools {
    public static let area = VoiceToolArea(
        id: "requests", tools: [], risks: [:], personaRules: nil)
}
