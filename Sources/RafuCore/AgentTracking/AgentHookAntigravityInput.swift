import Foundation

/// Antigravity's (`agy`) hook JSON uses camelCase keys and its own event
/// names. It is mapped to the Claude/Codex shape before the shared
/// normalization, as Cursor's is.
///
/// Only identity and lifecycle are read. `lastUserInput` (the prompt),
/// `transcriptPath`, `modelName`, `error`, and `toolCall.args` are never
/// copied into the result. `transcriptPath` is read for one test only: the
/// Antigravity desktop app and editor read the same hooks file, and their
/// events are refused.
public enum AgentHookAntigravityInput {
    /// The events of the activity hook (flat handler lists in `hooks.json`).
    public static let activityEventNames = [
        "SessionStart", "PreInvocation", "PostInvocation", "Stop",
    ]
    /// The one event of the answer hook (the grouped matcher form).
    public static let answerEventName = "PreToolUse"
    /// The path component that marks the command line program in
    /// `transcriptPath` (`antigravity/` is the desktop app,
    /// `antigravity-ide/` the editor).
    static let commandLineComponent = "antigravity-cli"

    /// `Stop` reasons that end a turn normally. `USER_CANCELED` is an
    /// interrupt; every other reason (errors, the `MAX_…` limits, an
    /// unknown value) is a failed turn.
    static let normalStopReasons: Set<String> = [
        "NO_TOOL_CALL", "TERMINAL_STEP_TYPE", "INJECTED_RESPONSE", "TERMINAL_CUSTOM_HOOK",
    ]

    static func normalize(_ input: [String: Any]) throws -> [String: Any] {
        guard let name = input["hookEventName"] as? String else {
            throw AgentHookEventError.unknownEvent
        }
        if let transcript = input["transcriptPath"] as? String, !isCommandLine(transcript) {
            throw AgentHookEventError.unknownEvent
        }
        let mapped: String
        switch name {
        case "SessionStart": mapped = "SessionStart"
        case "PreInvocation": mapped = "UserPromptSubmit"
        case "PostInvocation": mapped = "PostToolUse"
        case "PreToolUse": mapped = "PreToolUse"
        case "Stop": mapped = stopEventName(input["terminationReason"] as? String)
        default: throw AgentHookEventError.unknownEvent
        }
        var result: [String: Any] = ["hook_event_name": mapped]
        result["session_id"] = input["conversationId"]
        let cwd = (input["cwd"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        result["cwd"] = cwd ?? (input["workspacePaths"] as? [String])?.first
        if name == "PreToolUse", let call = input["toolCall"] as? [String: Any] {
            result["tool_name"] = call["name"]
            result["tool_use_id"] = call["id"]
        }
        return result
    }

    /// The common event name for a `Stop` with `reason`. A `Stop` with no
    /// reason at all reads as a normal turn end.
    static func stopEventName(_ reason: String?) -> String {
        guard let reason else { return "Stop" }
        if normalStopReasons.contains(reason) { return "Stop" }
        if reason == "USER_CANCELED" { return "Interrupt" }
        return "StopFailure"
    }

    /// Whether `transcriptPath` belongs to the command line program: one of
    /// its path components is `antigravity-cli`.
    static func isCommandLine(_ transcriptPath: String) -> Bool {
        transcriptPath.split(separator: "/").contains { $0 == commandLineComponent }
    }
}

/// What the hook helper does before it reads anything. Pure, so it is tested
/// without the helper process.
public enum AgentHookHelperPolicy {
    /// The environment key that tells the helper to write no event. Rafu's
    /// hidden usage run of `agy` sets it to `1`, so that run never makes a
    /// session row.
    public static let ignoreEventsKey = "RAFU_AGENT_EVENTS_IGNORE"

    /// Whether `environment` asks the helper to write no event.
    public static func ignoresEvents(environment: [String: String]) -> Bool {
        environment[ignoreEventsKey] == "1"
    }

    /// The JSON object Antigravity's activity hook prints (`SessionStart`,
    /// `PreInvocation`, `PostInvocation`, `Stop`). `agy` needs a JSON object
    /// from every hook. Never printed for `PreToolUse`: there an empty object
    /// blocks the tool in every mode (hand capture, `agy` 1.5.20).
    public static let antigravityActivityOutput = Data("{}\n".utf8)

    /// The JSON object Antigravity's answer hook (`PreToolUse`) prints: the
    /// pass-through. With it `agy` asks exactly as with no hook (hand
    /// capture, `agy` 1.5.20, `accept-edits`, `auto` and `plan`). An empty
    /// object, no output, or an unknown decision is not neutral.
    public static let antigravityAnswerOutput = Data(#"{"decision":"allow"}"#.utf8 + [0x0A])

    /// What the helper prints at once, before it reads standard input, for
    /// `provider` in the given mode. `nil`: print nothing.
    public static func immediateOutput(provider: AgentHookProvider, answering: Bool) -> Data? {
        guard provider == .agy else { return nil }
        return answering ? antigravityAnswerOutput : antigravityActivityOutput
    }
}
