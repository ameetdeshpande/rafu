import Foundation

/// The voice tools for small app actions (a new window, Now Playing, resume).
/// Empty on purpose: this file is the place where the small app tools package
/// adds its tools without an edit to the shared voice files. Each tool here
/// needs the user's answer to the open question "may voice do actions that are
/// not board tools?", which amends the decision record about voice (ADR 0035).
/// The runner is `VoiceToolExecutor.runAppTool`.
public nonisolated enum VoiceAppTools {
    public static let area = VoiceToolArea(
        id: "app", tools: [], risks: [:], personaRules: nil)
}
