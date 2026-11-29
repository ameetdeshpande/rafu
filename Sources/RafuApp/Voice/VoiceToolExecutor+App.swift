import AppKit
import Foundation
import RafuCore

/// Whether the system Now Playing can take a command now.
enum VoiceAppMediaState: Equatable {
    case ready
    case needsPermission
    case unavailable
    case notConnected
}

/// Every outside effect of the small app voice tools, in one value, so no
/// test opens a window, starts a media command or reads the real Agent
/// History. `live` is the real wiring; a test overrides `current` with a
/// `@TaskLocal` value.
nonisolated struct VoiceAppEffects: Sendable {
    /// Opens a new workspace window; `false` when no window host exists.
    var openWindow: @MainActor @Sendable () -> Bool
    var mediaState: @MainActor @Sendable () -> VoiceAppMediaState
    var sendMedia: @MainActor @Sendable (NowPlayingCommand) -> Void
    /// The Agent History sessions, or `nil` while the index is not loaded.
    /// Asking starts a load when none is running. It scans nothing itself.
    var historySessions: @MainActor @Sendable () -> [AgentHistorySessionSummary]?
    /// The folders of the window, as paths (the path and its resolved form).
    var windowFolders: @MainActor @Sendable (WorkspaceSession) -> [String]
    /// Adds the visible terminal node that resumes the session on the board.
    var resume:
        @MainActor @Sendable (AgentHistorySessionSummary, WorkspaceSession, CanvasBoardState) ->
            Void

    static let live = VoiceAppEffects(
        openWindow: {
            NSApp.activate()
            return WorkspaceWindowRegistry.shared.openWorkspaceWindow()
        },
        mediaState: {
            let player = NotchCompanionModel.shared.nowPlaying
            if player.needsPermission { return .needsPermission }
            if !player.isSystemMedia, !player.isConnected { return .notConnected }
            // With no known track there is nothing to control, and a command
            // would do nothing.
            if player.unavailable || !player.hasTrack { return .unavailable }
            return .ready
        },
        sendMedia: { command in
            let player = NotchCompanionModel.shared.nowPlaying
            switch command {
            case .playPause: player.togglePlayback()
            case .next: player.next()
            case .previous: player.previous()
            }
        },
        historySessions: {
            let store = AgentHistoryStore.shared
            store.loadIfNeeded()
            return store.phase == .ready ? store.index.sessions : nil
        },
        windowFolders: { session in
            guard let root = session.rootURL else { return [] }
            return [
                root.standardizedFileURL.path,
                root.resolvingSymlinksInPath().standardizedFileURL.path,
            ]
        },
        resume: { summary, session, board in
            session.resumeAgentSessionInEnsemble(summary, on: board)
        })

    @TaskLocal static var current: VoiceAppEffects = .live
}

/// The runner for the small app voice tools (`VoiceAppTools.area`): a new
/// window, the system Now Playing controls, and resume of the newest session
/// of one agent. No reply holds Agent History text, a track title or a path.
extension VoiceToolExecutor {
    static let notConnectedMediaMessage = "Connect Now Playing in Rafu's notch panel first."
    static let noMusicMessage =
        "Rafu sees no music to control. Start the music with Now Playing showing in the notch panel, then ask again."
    static let cannotOpenWindowMessage = "Rafu could not open a new window."
    static let historyLoadingMessage = "Agent History is loading. Ask again in a moment."
    static let noSessionMessage = "Rafu found no session of that agent for this folder."

    static func runAppTool(
        _ name: String, arguments: [String: Any], host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        let effects = VoiceAppEffects.current
        switch name {
        case VoiceAppTools.newWindow: return newWindow(effects: effects, host: host)
        case VoiceAppTools.nowPlaying:
            return nowPlaying(arguments, effects: effects, host: host)
        case VoiceAppTools.agentResume:
            return await agentResume(arguments, effects: effects, host: host)
        default: return failure("unknown_tool", unknownToolMessage)
        }
    }

    private static func okOutcome(_ extra: [String: VoiceJSON] = [:]) -> VoiceToolOutcome {
        var fields: [String: VoiceJSON] = ["status": "ok"]
        for (key, value) in extra { fields[key] = value }
        return VoiceToolOutcome(output: VoiceJSON.object(fields).jsonString(), summary: "ok")
    }

    private static func newWindow(effects: VoiceAppEffects, host: any VoiceToolHost)
        -> VoiceToolOutcome
    {
        if let refused = admitAppAction(host: host) { return refused }
        guard effects.openWindow() else {
            return failure("cannot_open_window", cannotOpenWindowMessage)
        }
        return okOutcome()
    }

    private static func nowPlaying(
        _ arguments: [String: Any], effects: VoiceAppEffects, host: any VoiceToolHost
    ) -> VoiceToolOutcome {
        let command: NowPlayingCommand
        switch (arguments["action"] as? String)?.lowercased() {
        case "play_pause": command = .playPause
        case "next": command = .next
        case "previous": command = .previous
        default:
            return failure(
                "invalid_arguments",
                "action must be one of \(VoiceAppTools.mediaActions.joined(separator: ", ")).")
        }
        switch effects.mediaState() {
        case .ready: break
        case .notConnected, .needsPermission:
            return failure("now_playing_not_connected", notConnectedMediaMessage)
        case .unavailable: return failure("now_playing_unavailable", noMusicMessage)
        }
        if let refused = admitAppAction(host: host) { return refused }
        // The reply is `ok` only: a track title and an artist are user data
        // that voice does not need.
        effects.sendMedia(command)
        return okOutcome()
    }

    private static func agentResume(
        _ arguments: [String: Any], effects: VoiceAppEffects, host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        let spoken = (arguments["agent"] as? String)?.lowercased() ?? ""
        let agent = agentAliases[spoken] ?? spoken
        guard let provider = VoiceAppTools.provider(forAgent: agent) else {
            return failure(
                "invalid_arguments",
                "agent must be one of \(VoiceAppTools.resumeAgents.joined(separator: ", ")).")
        }
        guard let target = host.voiceTarget(), let board = target.board else {
            return failure("no_ensemble", noBoardMessage)
        }
        let decision = VoicePolicy.decide(mode: board.agentControlMode, risk: .sensitive)
        if case .deny(let reason) = decision { return failure("agent_control_off", reason) }
        guard let sessions = effects.historySessions() else {
            return failure("history_loading", historyLoadingMessage)
        }
        guard
            let session = VoiceAppTools.newestSession(
                in: sessions, provider: provider, folders: effects.windowFolders(target.session)),
            let projectPath = session.projectPath
        else { return failure("no_session", noSessionMessage) }
        if let refused = admitAppAction(host: host) { return refused }
        if case .confirm = decision {
            // The title and the folder name are on the Mac's card only; they
            // are not in the reply to the backend.
            let request = VoiceConfirmRequest(
                appTool: VoiceAppTools.agentResume,
                title: "Resume the newest \(provider.displayName) session here?",
                summary: [
                    "Session: \(CanvasAgentText.singleLine(session.title, limit: 120))",
                    "Folder: \(AgentHistoryPath.displayName(of: projectPath))",
                ])
            if let refused = await askAppConfirm(request, host: host) { return refused }
        }
        let cardsBefore = board.cards
        let connectionsBefore = board.connections
        effects.resume(session, target.session, board)
        if board.cards != cardsBefore || board.connections != connectionsBefore {
            noteEffect(
                on: board, before: cardsBefore, connectionsBefore: connectionsBefore.count,
                host: host)
            if board.canUndo { host.undoLedger.record(board) }
        }
        return okOutcome(["agent": .string(agent)])
    }
}
