import Foundation
import Observation
import RafuCore

/// Where one Ensemble terminal node is: its board, its card and its
/// workspace. The three keys of `AgentProfileAssignmentStore`.
nonisolated struct CanvasAgentProfilePlace: Hashable, Sendable {
    let board: CanvasID
    let card: CanvasCardID
    let workspace: TerminalGroupWorkspaceKey?
}

/// The account one node uses for one agent kind.
nonisolated enum CanvasAgentAccount: Equatable, Sendable {
    /// The CLI's own default folder.
    case `default`
    case profile(UUID)
    /// The node names a profile that is not in the list any more.
    case missing(UUID)

    /// Two accounts are the same when both are the default, or both name
    /// the same profile id.
    func isSame(as other: CanvasAgentAccount) -> Bool {
        switch (self, other) {
        case (.default, .default): true
        case (.profile(let a), .profile(let b)), (.missing(let a), .missing(let b)),
            (.profile(let a), .missing(let b)), (.missing(let a), .profile(let b)):
            a == b
        default: false
        }
    }
}

/// Agent profiles on the Ensemble: resolution, the launcher's answer, the
/// "profile in use" record and names for agents.
///
/// Everything an agent sees goes through `agentName(_:)`: names only, never
/// a folder, an email or an icon.
@Observable
@MainActor
final class CanvasAgentProfiles {
    static let shared = CanvasAgentProfiles()

    /// Tests set this for one task tree instead of the shared instance.
    @TaskLocal static var override: CanvasAgentProfiles?

    static var current: CanvasAgentProfiles { override ?? shared }

    let assignments: AgentProfileAssignmentStore
    private(set) var profiles: [AgentProfile]
    /// The profile the launcher was last given, per node and kind (`nil` is
    /// the default account). Memory only, so the badge can say "A → B at next
    /// start" while an agent still runs on the old account.
    private(set) var inUse: [InUseKey: UUID?] = [:]

    nonisolated struct InUseKey: Hashable, Sendable {
        let board: CanvasID
        let card: CanvasCardID
        let kind: AgentProfileKind
    }

    @ObservationIgnored private let loadProfiles: @MainActor () -> [AgentProfile]
    @ObservationIgnored private let folderExists: @Sendable (String) async -> Bool
    @ObservationIgnored private var defaultsObserver: (any NSObjectProtocol)?

    init(
        assignments: AgentProfileAssignmentStore = AgentProfileAssignmentStore(),
        loadProfiles: @escaping @MainActor () -> [AgentProfile] = {
            AgentProfileStore().profiles
        },
        folderExists: @escaping @Sendable (String) async -> Bool = { path in
            await CanvasAgentProfiles.folderIsPresent(path)
        },
        observesDefaults: Bool = true
    ) {
        self.assignments = assignments
        self.loadProfiles = loadProfiles
        self.folderExists = folderExists
        profiles = loadProfiles()
        guard observesDefaults else { return }
        // Settings owns the profile list in its own store; a change there
        // writes user defaults, and this list follows it.
        defaultsObserver = NotificationCenter.default.addObserver(
            forName: UserDefaults.didChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.reloadProfiles() }
        }
    }

    func reloadProfiles() {
        let next = loadProfiles()
        if next != profiles { profiles = next }
    }

    @concurrent
    nonisolated static func folderIsPresent(_ path: String) async -> Bool {
        AgentProfileStore.folderExists(path)
    }

    // MARK: Resolution

    func profile(id: UUID) -> AgentProfile? { profiles.first { $0.id == id } }

    func profiles(of kind: AgentProfileKind) -> [AgentProfile] {
        profiles.filter { $0.kind == kind }
    }

    func resolution(at place: CanvasAgentProfilePlace, kind: AgentProfileKind)
        -> AgentProfileAssignmentStore.Resolution
    {
        assignments.resolve(
            node: place.card, board: place.board, workspace: place.workspace, kind: kind)
    }

    func account(at place: CanvasAgentProfilePlace, kind: AgentProfileKind)
        -> CanvasAgentAccount
    {
        guard let id = resolution(at: place, kind: kind).profileID else { return .default }
        return profile(id: id) == nil ? .missing(id) : .profile(id)
    }

    /// The profile name an agent may see for an account: `nil` for the
    /// default account, the name for a profile, and "unavailable" for a
    /// profile that is not there.
    func agentName(_ account: CanvasAgentAccount) -> String? {
        switch account {
        case .default: nil
        case .profile(let id): profile(id: id)?.name ?? Self.unavailableName
        case .missing: Self.unavailableName
        }
    }

    static let unavailableName = "unavailable"

    /// The user's words for an account: "the profile Personal", "the default
    /// account" or "a removed profile".
    func accountWords(_ account: CanvasAgentAccount) -> String {
        switch account {
        case .default: "the default account"
        case .profile(let id):
            profile(id: id).map { "the profile \($0.name)" } ?? "a removed profile"
        case .missing: "a removed profile"
        }
    }

    func folderPresent(_ path: String) async -> Bool { await folderExists(path) }

    // MARK: Launcher answer

    /// The answer to the launcher's `agent_profile` question for one node.
    /// `none` for the default account; `missing` for a profile that is not in
    /// the list or whose folder is not a folder now; else the folder text
    /// exactly as stored, the name, and the remove list (empty when the
    /// profile's switch is off). Records the profile in use for the badge.
    func answer(at place: CanvasAgentProfilePlace, kind: AgentProfileKind) async
        -> CanvasBridgeAgentProfile
    {
        let key = InUseKey(board: place.board, card: place.card, kind: kind)
        guard let id = resolution(at: place, kind: kind).profileID else {
            inUse[key] = .some(nil)
            return .defaultAccount
        }
        guard let profile = profile(id: id) else { return .missing }
        guard await folderExists(profile.configDirectory) else { return .missing }
        // The list may have changed while the folder check ran.
        guard let current = self.profile(id: id), current.configDirectory == profile.configDirectory
        else { return .missing }
        inUse[key] = .some(id)
        return CanvasBridgeAgentProfile(
            state: .profile, name: current.name, configDirectory: current.configDirectory,
            removes: current.cleansProviderVariables ? kind.removedVariables : [])
    }

    /// The profile the node's running agent got, when the launcher asked.
    func profileInUse(at place: CanvasAgentProfilePlace, kind: AgentProfileKind) -> UUID?? {
        inUse[InUseKey(board: place.board, card: place.card, kind: kind)]
    }

    // MARK: Badge

    /// The badge for a terminal node, or `nil` when each kind uses the
    /// default account and no change waits.
    func badge(
        at place: CanvasAgentProfilePlace, runningKind: AgentProfileKind?,
        home: String = NSHomeDirectory()
    ) -> CanvasAgentProfileBadge? {
        let entries = AgentProfileKind.allCases.map { kind in
            let resolution = resolution(at: place, kind: kind)
            return CanvasAgentProfileBadge.Entry(
                kind: kind, resolution: resolution,
                profile: resolution.profileID.flatMap(profile(id:)),
                inUse: profileInUse(at: place, kind: kind).map { used in
                    used.map { id in
                        profile(id: id)
                            ?? AgentProfile(
                                id: id, kind: kind, name: CanvasAgentProfileBadge.removedText,
                                configDirectory: "")
                    }
                })
        }
        return CanvasAgentProfileBadge.make(entries: entries, runningKind: runningKind, home: home)
    }

    // MARK: Selection

    /// A selection while an agent runs waits for the user's answer here.
    var pendingSwitch: CanvasAgentProfilePendingSwitch?

    /// The account the node would use after `choice` at the node level.
    func account(
        after choice: AgentProfileAssignmentStore.Choice?, at place: CanvasAgentProfilePlace,
        kind: AgentProfileKind
    ) -> CanvasAgentAccount {
        let id: UUID?
        switch choice {
        case .default: id = nil
        case .profile(let value): id = value
        case nil:
            id =
                (assignments.boardChoice(board: place.board, kind: kind)
                ?? assignments.workspaceChoice(workspace: place.workspace, kind: kind))?.profileID
        }
        guard let id else { return .default }
        return profile(id: id) == nil ? .missing(id) : .profile(id)
    }

    /// True while an agent of `kind` is connected in the node.
    func agentRuns(
        _ kind: AgentProfileKind, in card: CanvasCard, session: WorkspaceSession,
        bridge: CanvasLiveBridge = .shared
    ) -> Bool {
        guard case .terminal(let groupID) = card.content,
            let controller = session.terminal.terminalGroup(groupID)?.panes.first?.sessionID
        else { return false }
        return bridge.connectedProvider(controllerID: controller) == kind.rawValue
    }

    /// The agent kind that runs, or last ran, in a terminal node: the
    /// connected provider, else the agent an Ensemble tool started there.
    func runningKind(
        of card: CanvasCard, in session: WorkspaceSession, bridge: CanvasLiveBridge = .shared
    ) -> AgentProfileKind? {
        guard case .terminal(let groupID) = card.content else { return nil }
        var agent = session.terminal.terminalGroup(groupID)?.panes.first?.sessionID.flatMap {
            bridge.connectedProvider(controllerID: $0)
        }
        if agent == nil { agent = CanvasAgentCenter.shared.creator(of: card.id)?.agent }
        if agent == nil { agent = CanvasAgentCenter.shared.launchedAgent(of: card.id) }
        return agent.flatMap(AgentProfileKind.init(rawValue:))
    }

    /// The node's own choice for one kind.
    func selectNode(
        _ choice: AgentProfileAssignmentStore.Choice?, kind: AgentProfileKind,
        card: CanvasCardID, board: CanvasBoardState, session: WorkspaceSession
    ) {
        assignments.setNodeChoice(choice, board: board.id, card: card, kind: kind)
        selectionChanged(in: [board], session: session)
    }

    func selectBoardDefault(
        _ choice: AgentProfileAssignmentStore.Choice?, kind: AgentProfileKind,
        board: CanvasBoardState, session: WorkspaceSession
    ) {
        assignments.setBoardChoice(choice, board: board.id, kind: kind)
        selectionChanged(in: [board], session: session)
    }

    func selectWorkspaceDefault(
        _ choice: AgentProfileAssignmentStore.Choice?, kind: AgentProfileKind,
        session: WorkspaceSession
    ) {
        guard let workspace = session.canvas.workspace else { return }
        assignments.setWorkspaceChoice(choice, workspace: workspace, kind: kind)
        selectionChanged(in: Array(session.canvas.boards.values), session: session)
    }

    /// Part 3 checks the message links here.
    private func selectionChanged(in boards: [CanvasBoardState], session: WorkspaceSession) {}

    // MARK: Pruning

    /// Drops the node entries of cards that are no longer on the board.
    func prune(_ board: CanvasBoardState) {
        let cards = Set(board.cards.map(\.id))
        assignments.prune(board: board.id, keeping: cards)
        inUse = inUse.filter { $0.key.board != board.id || cards.contains($0.key.card) }
    }
}

extension CanvasAgentProfilePlace {
    @MainActor
    init(board: CanvasBoardState, card: CanvasCardID, session: WorkspaceSession) {
        self.init(board: board.id, card: card, workspace: session.canvas.workspace)
    }
}
