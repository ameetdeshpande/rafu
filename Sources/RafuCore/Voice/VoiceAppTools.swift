import Foundation

/// The voice tools for small app actions: a new window, the system Now
/// Playing controls, and resume of the newest session of one agent. The area
/// is data only. The runner is `VoiceToolExecutor.runAppTool`.
///
/// Voice reads no Agent History text. The backend never gets a session title,
/// a prompt, a transcript or a folder path, and never gets a track title or an
/// artist. The Confirm card shows the session title on the Mac only.
public nonisolated enum VoiceAppTools {
    public static let newWindow = "new_window"
    public static let nowPlaying = "now_playing"
    public static let agentResume = "agent_resume"

    /// The actions of `now_playing`, as the backend says them.
    public static let mediaActions = ["play_pause", "next", "previous"]
    /// The agents of `agent_resume`, as the backend says them.
    public static let resumeAgents = ["claude", "codex", "agy"]

    public static let area = VoiceToolArea(
        id: "app",
        tools: [
            VoiceToolSchema.tool(
                newWindow, "Open a new Rafu workspace window."),
            VoiceToolSchema.tool(
                nowPlaying,
                "Control the music that plays on this Mac: play or pause, next track, previous track. The reply does not name the track.",
                [
                    "action": VoiceToolSchema.property(
                        "string", "What to do.",
                        ["enum": .array(mediaActions.map { .string($0) })])
                ], required: ["action"]),
            VoiceToolSchema.tool(
                agentResume,
                "Resume the newest session of one agent, for the folder of the front window, as a terminal in the visible Ensemble. You cannot name or describe a session.",
                [
                    "agent": VoiceToolSchema.property(
                        "string", "Which agent to resume.",
                        ["enum": .array(resumeAgents.map { .string($0) })])
                ], required: ["agent"]),
        ],
        risks: [newWindow: .edit, nowPlaying: .edit, agentResume: .sensitive],
        personaRules: """
            App tools: new_window opens a new workspace window. now_playing sends play_pause, next or \
            previous to the music that plays on this Mac; it never tells you the track, so do not say \
            what plays. agent_resume resumes the newest session of that agent (claude, codex or agy) for \
            the folder of the visible window, in the visible Ensemble; you cannot name or describe a \
            session, and you never read Agent History.
            """)

    /// The agent history provider for a spoken agent name, or `nil`.
    public static func provider(forAgent agent: String) -> AgentHistoryProvider? {
        switch agent {
        case "claude": .claudeCode
        case "codex": .codex
        case "agy": .antigravity
        default: nil
        }
    }

    /// The newest session of `provider` whose project folder is one of
    /// `folders` or below one of them. The date is `updatedAt`, else
    /// `startedAt`, else the file's modification date. A session with no
    /// recorded folder is never taken. When two sessions have the same date,
    /// the first in the list wins.
    public static func newestSession(
        in sessions: [AgentHistorySessionSummary], provider: AgentHistoryProvider,
        folders: [String]
    ) -> AgentHistorySessionSummary? {
        var best: AgentHistorySessionSummary?
        var bestDate = Date.distantPast
        for session in sessions where session.provider == provider {
            guard let path = session.projectPath, path.hasPrefix("/"),
                folders.contains(where: { AgentHistoryPath.isPath(path, inside: $0) })
            else { continue }
            let date = session.updatedAt ?? session.startedAt ?? session.modificationDate
            if best == nil || date > bestDate {
                best = session
                bestDate = date
            }
        }
        return best
    }
}
