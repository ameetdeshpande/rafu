import Foundation
import RafuCore

/// One visible terminal for the CLI's own sign-in or sign-out of one profile
/// (or of the default account). It owns an empty temporary working folder and
/// the terminal controller. The process starts only when the sheet mounts the
/// terminal view, and `close()` ends it and removes the folder.
///
/// Rafu does not read the terminal text and does not type into it.
///
/// The spec has no `agentProvider`. With `nil`, the controller is not an
/// Agent Terminal: no Antigravity launch record, no agent resource kind, no
/// launched-agent identity, and no agent group. The controller is not in a
/// workspace terminal manager, so no attention, notch or hook tracking sees
/// it either.
@MainActor
final class AgentProfileSignInTerminal {
    enum Action: Equatable, Sendable {
        case signIn(AgentProfileSignInKind?)
        case signOut
    }

    enum Failure: Error, Equatable {
        case notInstalled
        case flowNotStarted
        case couldNotMakeWorkingFolder
    }

    let spec: TerminalProcessSpec
    let workingFolder: URL
    let controller: WorkspaceTerminalController

    private var isClosed = false

    private init(spec: TerminalProcessSpec, workingFolder: URL) {
        self.spec = spec
        self.workingFolder = workingFolder
        controller = WorkspaceTerminalController(index: 1, spec: spec)
    }

    /// The arguments of an action, or `nil` when Rafu does not start it (a
    /// Codex API key).
    nonisolated static func arguments(kind: AgentProfileKind, action: Action) -> [String]? {
        switch action {
        case .signIn(let signIn): AgentProfileSignIn.loginArguments(kind: kind, signIn: signIn)
        case .signOut: AgentProfileSignIn.logoutArguments(kind: kind)
        }
    }

    /// Pure. The environment is the curated `PATH` of an Agent Terminal plus
    /// the one folder variable of a profile; nothing else is added. The
    /// terminal base set (`TERM`, `LANG`, `HOME`, …) comes from the terminal.
    nonisolated static func specification(
        kind: AgentProfileKind,
        executableURL: URL,
        arguments: [String],
        folder: String?,
        workingFolder: String
    ) -> TerminalProcessSpec {
        var environment = [
            RafuConductorEnvironment.path: ConductorAdapterProbeSupport.path(
                prependingParentOf: executableURL, to: RafuConductorEnvironment.curatedPath)
        ]
        if let folder { environment[kind.folderVariable] = folder }
        return TerminalProcessSpec(
            executableURL: executableURL,
            arguments: arguments,
            currentDirectoryPath: workingFolder,
            environment: environment,
            roleBadge: "sign in",
            resourceAttribution: "\(kind.displayName) (sign in)")
    }

    /// Makes the working folder and the controller. Starts no process.
    static func make(
        kind: AgentProfileKind,
        folder: String?,
        action: Action,
        executableURL: URL?,
        temporaryRoot: URL = FileManager.default.temporaryDirectory
    ) throws(Failure) -> AgentProfileSignInTerminal {
        guard let executableURL else { throw .notInstalled }
        guard let arguments = arguments(kind: kind, action: action) else {
            throw .flowNotStarted
        }
        let working = temporaryRoot.appendingPathComponent(
            "rafu-sign-in-\(UUID().uuidString)", isDirectory: true)
        do {
            try FileManager.default.createDirectory(
                at: working, withIntermediateDirectories: false,
                attributes: [.posixPermissions: 0o700])
        } catch {
            throw .couldNotMakeWorkingFolder
        }
        let spec = specification(
            kind: kind, executableURL: executableURL, arguments: arguments, folder: folder,
            workingFolder: working.path)
        return AgentProfileSignInTerminal(spec: spec, workingFolder: working)
    }

    /// Ends the process (when it runs) and removes the working folder. Safe
    /// to call more than once.
    func close() {
        guard !isClosed else { return }
        isClosed = true
        if controller.hasLiveProcess { controller.shutdown() }
        try? FileManager.default.removeItem(at: workingFolder)
    }
}
