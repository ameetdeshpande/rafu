import Foundation
import RafuCore

/// Scrubs host-session identifiers out of an environment headed for a
/// terminal child process.
///
/// A terminal's shell (and any agent CLI started inside it) begins a new,
/// top-level session. When Rafu itself was launched from inside an agent
/// session — e.g. Rafu Lightning started from a Claude Code terminal — the
/// app process inherits that agent's own session variables. Those describe
/// the process that launched Rafu, not the PTY child being started now, so
/// forwarding them makes the child believe it is a nested/child session of
/// an agent that is not actually its parent (same reasoning as the NO_COLOR
/// removal in `CanvasTerminalBootstrap.prepare`).
///
/// The same holds for Rafu's own terminal state. Rafu can be started from another
/// Rafu terminal, so the app can inherit that terminal's wrapper folder in `PATH`
/// and its `RAFU_CANVAS_*` keys. A new Ensemble terminal gets fresh ones, so the
/// scrub drops the inherited ones. A wrapper folder left in `PATH` made the
/// launcher start the other terminal's wrapper in a loop.
nonisolated struct TerminalChildEnvironment {
    /// The keys a running Claude Code session sets for its own children: its
    /// socket, token, entrypoint, exec path, and bridge/session ids. An exact
    /// list, not a `CLAUDE_CODE_` prefix: user configuration also uses that
    /// prefix (for example `CLAUDE_CODE_USE_BEDROCK` set through
    /// `launchctl setenv`) and must reach the child, as must `ANTHROPIC_*`
    /// and `CLAUDE_CONFIG_DIR`.
    static let hostSessionKeys: Set<String> = [
        "CLAUDECODE", "CLAUDE_PID", "CLAUDE_EFFORT",
        "CLAUDE_CODE_SESSION_ID", "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_EXECPATH", "CLAUDE_CODE_MESSAGING_SOCKET", "CLAUDE_CODE_MESSAGING_TOKEN",
        "CLAUDE_CODE_BRIDGE_SESSION_ID", "CLAUDE_CODE_SESSION_ATTENDED",
    ]

    /// Key prefix of the per-terminal Ensemble bridge state. The bootstrap sets fresh values.
    private static let ensembleKeyPrefix = "RAFU_CANVAS_"

    /// What `sanitizeOwnEnvironment` changes in the app's own process
    /// environment. Pure, so a test can check it without touching `environ`.
    struct OwnEnvironmentChanges: Equatable {
        /// Every inherited `RAFU_CANVAS_*` key.
        var removedKeys: [String]
        /// The new `PATH`, only when an inherited launcher folder was in it.
        var path: String?

        var isEmpty: Bool { removedKeys.isEmpty && path == nil }
    }

    /// The `RAFU_CANVAS_*` keys and `rafu-canvas-shell-*` `PATH` entries that
    /// the process inherited. They belong to the Ensemble terminal that
    /// started this app (a release Rafu, when a script launches Lightning
    /// from its terminal), never to this app. Sorted, for a stable result.
    static func ownEnvironmentChanges(_ environment: [String: String])
        -> OwnEnvironmentChanges
    {
        let keys = environment.keys.filter { $0.hasPrefix(ensembleKeyPrefix) }.sorted()
        var path: String?
        if let current = environment["PATH"] {
            let cleaned = RafuConductorEnvironment.withoutLauncherFolders(current)
            if cleaned != current { path = cleaned }
        }
        return OwnEnvironmentChanges(removedKeys: keys, path: path)
    }

    /// Run once, first thing at launch. An inherited launcher folder at the
    /// front of `PATH` made the agent probe find the other Rafu's `claude`
    /// script, and an inherited `RAFU_CANVAS_SOCKET` could be taken for this
    /// app's own. After this, neither this process nor any child it starts
    /// without its own environment sees them.
    @discardableResult
    static func sanitizeOwnEnvironment(
        environment: [String: String] = ProcessInfo.processInfo.environment,
        unset: (String) -> Void = { _ = unsetenv($0) },
        set: (String, String) -> Void = { _ = setenv($0, $1, 1) }
    ) -> OwnEnvironmentChanges {
        let changes = ownEnvironmentChanges(environment)
        for key in changes.removedKeys { unset(key) }
        if let path = changes.path { set("PATH", path) }
        return changes
    }

    static func scrubbed(_ environment: [String: String]) -> [String: String] {
        var result = environment.filter { key, _ in
            !hostSessionKeys.contains(key) && !key.hasPrefix(ensembleKeyPrefix)
                && key != "MCP_PROTOCOL_NEGOTIATION"
        }
        if let path = result["PATH"] {
            result["PATH"] = path.split(separator: ":", omittingEmptySubsequences: false)
                .filter { entry in
                    let name = entry.split(separator: "/").last.map(String.init) ?? ""
                    return !name.hasPrefix(CanvasBridgeLaunch.wrapperDirectoryPrefix)
                }
                .joined(separator: ":")
        }
        return result
    }
}
