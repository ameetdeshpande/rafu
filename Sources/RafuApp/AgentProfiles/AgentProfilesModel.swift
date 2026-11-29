import Foundation
import Observation
import RafuCore

/// The model of Settings ▸ Agents ▸ Agent profiles: the rows and their
/// statuses, create, rename, icon, remove, the found folders and the
/// launcher scan.
///
/// Checks run only on a user action (Check, Check All, the palette), when the
/// pane opens for a result older than 10 minutes, and after a sign-in process
/// ends. No timer. Each check, listing and file read runs off the main actor.
/// Statuses and emails are kept in memory only.
@Observable
@MainActor
final class AgentProfilesModel {
    static let shared = AgentProfilesModel()

    typealias RowState = AgentProfileCheckState

    /// One row of the list: the Default account of a kind, or a profile.
    struct Row: Identifiable, Equatable {
        let target: AgentProfileChecker.Target
        var id: String { target.id }
        var kind: AgentProfileKind { target.kind }

        var profile: AgentProfile? {
            guard case .profile(let profile) = target else { return nil }
            return profile
        }

        var name: String { profile?.name ?? "Default" }
        var icon: AgentProfileIcon { profile?.icon ?? .fallback }

        /// The folder text of a profile; `nil` for Default.
        var folder: String? { profile?.configDirectory }
    }

    /// One launcher script found by the scan. The scan result keeps three
    /// facts only; nothing else from the file is here.
    struct FoundLauncher: Identifiable, Equatable {
        let fileName: String
        let kind: AgentProfileKind
        let suggestedName: String
        let scan: AgentProfileLauncherScanResult
        var id: String { fileName }

        /// The folder Rafu read, when it understood the line.
        var folder: String? {
            guard case .found(_, let path) = scan.folder else { return nil }
            return path
        }

        /// Names the script removes that a profile does not remove.
        var extraUnsetNames: [String] {
            let known = Set(kind.removedVariables + [kind.folderVariable])
            return scan.unsetNames.filter { !known.contains($0) }
        }
    }

    enum LauncherScanState: Equatable {
        case notScanned
        case scanning
        case scanned
    }

    enum FolderChoice: Equatable {
        /// Rafu makes this folder, empty, with mode 0700.
        case makeNew(String)
        /// Rafu uses this folder and changes nothing in it.
        case existing(String)
    }

    struct CreateRequest: Equatable {
        var kind: AgentProfileKind
        var name: String
        var icon: AgentProfileIcon?
        var folder: FolderChoice
        var signIn: AgentProfileSignInKind?
    }

    enum CreateError: Error, Equatable {
        case invalid(AgentProfileValidation.Problem)
        /// The "make a new folder" path exists; the sheet switches to "Use an
        /// existing folder".
        case folderExists(String)
        case couldNotMake
    }

    struct Dependencies {
        var checker: AgentProfileChecker
        var folderMaker: AgentProfileFolderMaker
        var files: any AgentProfileFileAccess
        var executable: @Sendable (AgentProfileKind) async -> URL?
        var home: String
        var now: @MainActor () -> Date
        var workspaceRoots: @MainActor () -> [String]
        var emailIsOn: @MainActor () -> Bool

        static var live: Dependencies {
            let executable: @Sendable (AgentProfileKind) async -> URL? = { kind in
                await ConductorAdapterRegistry.adapter(for: kind.cli)?.probe().executableURL
            }
            return Dependencies(
                checker: AgentProfileChecker(executable: executable),
                folderMaker: AgentProfileFolderMaker(),
                files: AgentProfileLocalFileAccess(),
                executable: executable,
                home: NSHomeDirectory(),
                now: { Date() },
                workspaceRoots: {
                    WorkspaceWindowRegistry.shared.entries.values.compactMap {
                        $0.rootURL()?.path
                    }
                },
                emailIsOn: { AgentProfileEmailPreference.isOn() })
        }
    }

    static let staleAge: TimeInterval = AgentProfileChecker.defaultMaximumAge
    nonisolated static let launcherFolder = ".local/bin"
    nonisolated static let maximumLauncherFiles = 64

    let store: AgentProfileStore
    private(set) var states: [String: RowState] = [:]
    private(set) var foundFolders: [AgentProfileDiscovery.Candidate] = []
    private(set) var launchers: [FoundLauncher] = []
    private(set) var launcherScanState: LauncherScanState = .notScanned
    /// `nil` until the first probe answers.
    private(set) var installed: [AgentProfileKind: Bool] = [:]
    /// Set by the palette command "New Agent Profile…"; the section opens
    /// the create sheet and clears it.
    var pendingCreateRequest = false

    @ObservationIgnored private let dependencies: Dependencies
    @ObservationIgnored private var checkTasks: [AgentProfileKind: Task<Void, Never>] = [:]
    @ObservationIgnored private var queued: [AgentProfileKind: [AgentProfileChecker.Target]] = [:]

    init(store: AgentProfileStore = .shared, dependencies: Dependencies = .live) {
        self.store = store
        self.dependencies = dependencies
    }

    var home: String { dependencies.home }

    // MARK: - Rows

    func rows(of kind: AgentProfileKind) -> [Row] {
        [Row(target: .default(kind))] + store.profiles(of: kind).map { Row(target: .profile($0)) }
    }

    var allRows: [Row] {
        AgentProfileKind.allCases.flatMap(rows(of:))
    }

    func state(of row: Row) -> RowState {
        states[row.id] ?? .notChecked
    }

    // MARK: - Checks

    func check(_ row: Row) {
        enqueue([row.target])
    }

    func checkAll() {
        enqueue(allRows.map(\.target))
    }

    /// Checks each row with no result, or a result older than 10 minutes.
    /// Called when the pane opens.
    func checkStale() {
        let now = dependencies.now()
        let stale = allRows.filter { row in
            switch state(of: row) {
            case .notChecked: true
            case .checking: false
            case .checked(_, let at): now.timeIntervalSince(at) > Self.staleAge
            }
        }
        enqueue(stale.map(\.target))
    }

    /// Checks one target and returns the status (after a sign-in ends).
    func checkNow(_ target: AgentProfileChecker.Target) async -> AgentProfileStatus {
        states[target.id] = .checking
        let status = await dependencies.checker.check(
            target, includesEmail: dependencies.emailIsOn())
        states[target.id] = .checked(status, at: dependencies.now())
        return status
    }

    /// One check at a time for each kind, so a slow CLI never runs many
    /// processes. The two kinds run side by side.
    private func enqueue(_ targets: [AgentProfileChecker.Target]) {
        for target in targets where states[target.id] != .checking {
            let kind = target.kind
            guard !(queued[kind] ?? []).contains(where: { $0.id == target.id }) else { continue }
            queued[kind, default: []].append(target)
            states[target.id] = .checking
        }
        for kind in AgentProfileKind.allCases where checkTasks[kind] == nil {
            guard !(queued[kind] ?? []).isEmpty else { continue }
            checkTasks[kind] = Task { [weak self] in await self?.drain(kind) }
        }
    }

    private func drain(_ kind: AgentProfileKind) async {
        while let target = queued[kind]?.first {
            queued[kind]?.removeFirst()
            let status = await dependencies.checker.check(
                target, includesEmail: dependencies.emailIsOn())
            guard !Task.isCancelled else { break }
            // A profile removed during the check has no row any more.
            if case .profile(let profile) = target, store.profile(id: profile.id) == nil {
                states.removeValue(forKey: target.id)
                continue
            }
            states[target.id] = .checked(status, at: dependencies.now())
        }
        checkTasks[kind] = nil
    }

    /// Waits for the running checks. For tests.
    func waitForChecks() async {
        while let task = checkTasks.values.first {
            await task.value
        }
    }

    // MARK: - Install state

    func refreshInstalled() async {
        for kind in AgentProfileKind.allCases {
            installed[kind] = await dependencies.executable(kind) != nil
        }
    }

    func executableURL(for kind: AgentProfileKind) async -> URL? {
        await dependencies.executable(kind)
    }

    // MARK: - Create, rename, icon, remove

    /// The suggested folder of a new profile: `~/.claude-<slug>`.
    func suggestedFolder(kind: AgentProfileKind, name: String) -> String {
        dependencies.home + "/" + AgentProfileFolderName.suggested(kind: kind, name: name)
    }

    func create(_ request: CreateRequest) async -> Result<AgentProfile, CreateError> {
        switch AgentProfileValidation.name(
            request.name, kind: request.kind, existing: store.profiles, excluding: nil)
        {
        case .success: break
        case .failure(let problem): return .failure(.invalid(problem))
        }
        guard store.profiles.count < AgentProfileStore.limit else {
            return .failure(.invalid(.limitReached))
        }

        switch request.folder {
        case .existing(let text):
            return add(request, folder: text, createdByRafu: false)
        case .makeNew(let text):
            let path: String
            switch AgentProfileValidation.folder(
                text, kind: request.kind, home: dependencies.home,
                workspaceRoots: dependencies.workspaceRoots(), existing: store.profiles,
                excluding: nil, isDirectory: { _ in true })
            {
            case .success(let value): path = value
            case .failure(let problem): return .failure(.invalid(problem))
            }
            do {
                try await dependencies.folderMaker.make(at: path)
            } catch .alreadyExists {
                return .failure(.folderExists(path))
            } catch {
                return .failure(.couldNotMake)
            }
            let result = add(request, folder: path, createdByRafu: true)
            if case .failure = result {
                await dependencies.folderMaker.undoMake(at: path)
            }
            return result
        }
    }

    private func add(_ request: CreateRequest, folder: String, createdByRafu: Bool)
        -> Result<AgentProfile, CreateError>
    {
        let files = dependencies.files
        let result = store.add(
            kind: request.kind, name: request.name, folder: folder, home: dependencies.home,
            workspaceRoots: dependencies.workspaceRoots(), expectedSignIn: request.signIn,
            createdByRafu: createdByRafu, icon: request.icon,
            isDirectory: { files.isDirectory($0) })
        switch result {
        case .success(let profile):
            foundFolders.removeAll {
                dependencies.home + "/" + $0.folderName == profile.configDirectory
            }
            return .success(profile)
        case .failure(let problem):
            return .failure(.invalid(problem))
        }
    }

    @discardableResult
    func rename(_ id: UUID, to name: String) -> Result<AgentProfile, AgentProfileValidation.Problem>
    {
        store.rename(id, to: name)
    }

    @discardableResult
    func changeIcon(_ id: UUID, to icon: AgentProfileIcon?)
        -> Result<AgentProfile, AgentProfileValidation.Problem>
    {
        store.setIcon(id, to: icon)
    }

    /// Removes Rafu's record. The folder stays unless Rafu made it and
    /// `moveToTrash` is on. Returns `false` when the Trash step failed; the
    /// record is removed in each case.
    @discardableResult
    func remove(_ id: UUID, moveToTrash: Bool) async -> Bool {
        guard let profile = store.profile(id: id) else { return true }
        store.remove(id)
        states.removeValue(forKey: AgentProfileChecker.Target.profile(profile).id)
        await dependencies.checker.forget(.profile(profile))
        guard moveToTrash, profile.createdByRafu else { return true }
        do {
            try await dependencies.folderMaker.trash(profile)
            return true
        } catch {
            return false
        }
    }

    // MARK: - Found on this Mac

    /// Lists the names in the home folder off the main actor and keeps the
    /// `.claude-*` and `.codex-*` folders that no profile uses. Opens no file.
    func scanFoundFolders() async {
        let files = dependencies.files
        let home = dependencies.home
        let found = await Self.foundFolders(files: files, home: home)
        let used = Set(store.profiles.map(\.configDirectory))
        foundFolders = found.filter { !used.contains(home + "/" + $0.folderName) }
    }

    @concurrent
    private nonisolated static func foundFolders(files: any AgentProfileFileAccess, home: String)
        async -> [AgentProfileDiscovery.Candidate]
    {
        let names = files.entryNames(inFolder: home) ?? []
        return AgentProfileDiscovery.candidates(homeEntryNames: names).filter {
            files.isDirectory(home + "/" + $0.folderName)
        }
    }

    // MARK: - Launcher scripts

    /// Only from the button. Lists `~/.local/bin` names that start with
    /// `claude-` or `codex-` and reads at most 4 KiB of each regular file,
    /// at most 64 files. Keeps three facts of each; logs nothing.
    func scanLaunchers() async {
        launcherScanState = .scanning
        let files = dependencies.files
        let home = dependencies.home
        launchers = await Self.launchers(files: files, home: home)
        launcherScanState = .scanned
    }

    @concurrent
    private nonisolated static func launchers(files: any AgentProfileFileAccess, home: String)
        async -> [FoundLauncher]
    {
        let folder = home + "/" + launcherFolder
        let names = (files.entryNames(inFolder: folder) ?? [])
            .filter { AgentProfileLauncherScan.kindAndName(fileName: $0) != nil }
            .sorted()
        var result: [FoundLauncher] = []
        for name in names.prefix(maximumLauncherFiles) {
            guard let (fileKind, suggested) = AgentProfileLauncherScan.kindAndName(fileName: name)
            else { continue }
            let path = folder + "/" + name
            guard files.isRegularFile(path),
                let data = files.readPrefix(path, maxBytes: AgentProfileLauncherScan.maximumBytes)
            else { continue }
            let scan = AgentProfileLauncherScan.scan(data, home: home)
            var kind = fileKind
            if case .found(let variableKind, _) = scan.folder { kind = variableKind }
            result.append(
                FoundLauncher(fileName: name, kind: kind, suggestedName: suggested, scan: scan))
        }
        return result
    }

    /// `true` when a profile of the launcher's kind already uses its folder.
    func isAdded(_ launcher: FoundLauncher) -> Bool {
        guard let folder = launcher.folder else { return false }
        return store.profiles.contains { $0.kind == launcher.kind && $0.configDirectory == folder }
    }

    // MARK: - Texts

    /// The text of a create or rename problem (section 14.7 of the plan).
    func message(for error: CreateError, kind: AgentProfileKind, folder: String?) -> String {
        switch error {
        case .folderExists:
            "This folder is there already. Rafu will use it and change nothing in it."
        case .couldNotMake:
            "Rafu could not make this folder. Select another place."
        case .invalid(let problem):
            message(for: problem, kind: kind, folder: folder)
        }
    }

    func message(
        for problem: AgentProfileValidation.Problem, kind: AgentProfileKind, folder: String?
    ) -> String {
        switch problem {
        case .nameEmpty: "Enter a name."
        case .nameTooLong: "Use 40 characters or fewer."
        case .nameNotOneLine: "Use one line for the name."
        case .nameInUse: "Another \(kind.displayName) profile has this name."
        case .folderNotAbsolute: "Enter a full folder path, such as ~/.claude-work."
        case .folderHasControlCharacter: "The folder path has a character that is not permitted."
        case .folderTooLong: "The folder path is too long."
        case .folderIsRoot, .folderIsHome:
            "Select a folder in your home folder, not the home folder itself."
        case .folderIsDefaultAccount:
            "This is the default folder of \(kind.displayName). The Default profile already uses it."
        case .folderNotFound: "Rafu cannot find this folder."
        case .folderInWorkspace: "Select a folder that is not in a project."
        case .folderInUse:
            if let owner = folder.flatMap({ text in
                let path = try? AgentProfileValidation.normalizedFolder(text, home: home).get()
                return store.profiles(of: kind).first { $0.configDirectory == path }
            }) {
                "The profile \(owner.name) already uses this folder."
            } else {
                "Another profile already uses this folder."
            }
        case .limitReached: "Rafu keeps at most 16 profiles. Remove one first."
        case .profileNotFound: "This profile is not there any more."
        }
    }
}
