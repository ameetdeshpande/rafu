import Foundation
import RafuCore

/// Runs the status command of one agent CLI for one profile (or for the
/// default account) and keeps the answer in memory for a while.
///
/// The check uses the bounded probe runner with `.capture`, because the status
/// text is the answer. It reads the output once, parses it into a value that
/// cannot hold a token or an organisation id, and drops the output. It never
/// logs the output. The status command may write into the profile folder (a
/// lock file, a backup, a `tmp` folder), so a missing folder is reported
/// without a run: the command would make it.
nonisolated struct AgentProfileChecker: Sendable {
    enum Target: Hashable, Sendable {
        case profile(AgentProfile)
        case `default`(AgentProfileKind)

        var kind: AgentProfileKind {
            switch self {
            case .profile(let profile): profile.kind
            case .default(let kind): kind
            }
        }

        /// The cache key. A profile keeps its identity when it is renamed.
        var id: String {
            switch self {
            case .profile(let profile): "profile:\(profile.id.uuidString)"
            case .default(let kind): "default:\(kind.rawValue)"
            }
        }
    }

    static let defaultMaximumAge: TimeInterval = 10 * 60

    let runner: any ConductorProbeCommandRunning
    let executable: @Sendable (AgentProfileKind) async -> URL?
    let isDirectory: @Sendable (String) -> Bool
    let home: String
    let userName: String
    let now: @Sendable () -> Date

    private let cache = Cache()

    init(
        runner: any ConductorProbeCommandRunning = ConductorProbeProcessRunner(
            timeout: .seconds(5), maximumOutputBytes: 16 * 1_024),
        executable: @escaping @Sendable (AgentProfileKind) async -> URL? = { kind in
            await ConductorAdapterRegistry.adapter(for: kind.cli)?.probe().executableURL
        },
        isDirectory: @escaping @Sendable (String) -> Bool = AgentProfileStore.folderExists,
        home: String = NSHomeDirectory(),
        userName: String = NSUserName(),
        now: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.runner = runner
        self.executable = executable
        self.isDirectory = isDirectory
        self.home = home
        self.userName = userName
        self.now = now
    }

    /// Checks one target and remembers the answer. `includesEmail` is `true`
    /// only when the user turned on "Show account email".
    @concurrent
    func check(_ target: Target, includesEmail: Bool) async -> AgentProfileStatus {
        let status = await performCheck(target, includesEmail: includesEmail)
        if !Task.isCancelled {
            await cache.store(status, for: target.id, at: now())
        }
        return status
    }

    /// The last answer for the target, when it is not older than `maxAge`.
    func cached(
        _ target: Target, maxAge: TimeInterval = AgentProfileChecker.defaultMaximumAge
    ) async -> AgentProfileStatus? {
        await cache.value(for: target.id, maxAge: maxAge, at: now())
    }

    func forget(_ target: Target) async {
        await cache.remove(target.id)
    }

    // MARK: - Check

    private func performCheck(_ target: Target, includesEmail: Bool) async -> AgentProfileStatus {
        let kind = target.kind
        guard let executableURL = await executable(kind) else {
            return AgentProfileStatus(state: .notInstalled)
        }
        var folder: String?
        if case .profile(let profile) = target {
            guard isDirectory(profile.configDirectory) else {
                return AgentProfileStatus(state: .folderMissing)
            }
            folder = profile.configDirectory
        }

        let arguments: [String]
        switch kind {
        case .claude: arguments = ["auth", "status", "--json"]
        case .codex: arguments = ["login", "status"]
        }
        let outcome = await runner.run(
            executableURL: executableURL, arguments: arguments,
            environment: environment(kind: kind, executableURL: executableURL, folder: folder),
            outputPolicy: .capture)
        guard case .completed(let completion) = outcome else {
            return AgentProfileStatus(state: .couldNotCheck)
        }
        switch kind {
        case .claude:
            return AgentProfileStatus.claude(
                output: completion.standardOutput, exitCode: completion.terminationStatus,
                expectedFolder: folder, includesEmail: includesEmail, now: now())
        case .codex:
            // The stream that carries the Codex line is not verified, so the
            // parser reads both.
            var output = completion.standardOutput
            output.append(0x0A)
            output.append(completion.standardError)
            return AgentProfileStatus.codex(
                output: output, exitCode: completion.terminationStatus)
        }
    }

    /// Exactly `PATH`, `HOME`, `USER` and `LOGNAME`, plus the one folder
    /// variable of a profile. Nothing is inherited, so an API key or a gateway
    /// variable of the Rafu process cannot reach the status command.
    private func environment(kind: AgentProfileKind, executableURL: URL, folder: String?)
        -> [String: String]
    {
        var result: [String: String] = [
            RafuConductorEnvironment.path: ConductorAdapterProbeSupport.path(
                prependingParentOf: executableURL, to: RafuConductorEnvironment.curatedPath),
            "HOME": home,
            "USER": userName,
            "LOGNAME": userName,
        ]
        if let folder { result[kind.folderVariable] = folder }
        return result
    }

    // MARK: - Cache

    /// Memory only. The value never reaches user defaults or a log.
    private actor Cache {
        private var entries: [String: (status: AgentProfileStatus, at: Date)] = [:]

        func store(_ status: AgentProfileStatus, for id: String, at date: Date) {
            entries[id] = (status, date)
        }

        func value(for id: String, maxAge: TimeInterval, at date: Date) -> AgentProfileStatus? {
            guard let entry = entries[id], date.timeIntervalSince(entry.at) <= maxAge else {
                return nil
            }
            return entry.status
        }

        func remove(_ id: String) {
            entries.removeValue(forKey: id)
        }
    }
}
