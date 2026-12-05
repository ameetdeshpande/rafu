import Foundation
import Observation

/// A request from a notice (or the command palette) to the Agents pane of
/// one window: open that agent's Setup and start the combined Connect.
nonisolated struct AgentConnectRequest: Equatable, Sendable {
    let id = UUID()
    let owner: ObjectIdentifier
    let cli: ConductorCLIID
}

/// The app-wide owner of the "agent is not connected" notice: the shown
/// keys, the on/off switch, and the open notice of each terminal.
///
/// The gate runs in this order, and each step that fails stops with no
/// file read: the switch is on; the key `<agent>.<need>` was not shown; the
/// tools need only in an Ensemble terminal; the cached state is not "in
/// place". Only then one read of that agent's files runs, off the main
/// actor (`AgentIntegrationStatusStore.refresh(_:includeTools:)`). A file
/// Rafu cannot read gives no notice.
///
/// The notice writes nothing. Connect shows the Agents pane, which builds
/// the reviewed change; only its sheet writes.
@MainActor
@Observable
final class AgentConnectNoticeStore {
    static let shared = AgentConnectNoticeStore()

    /// The list of shown keys, such as `antigravity.tools`. No path, no
    /// file content.
    static let shownKey = "agentConnectNotice.shown"
    /// The Settings switch "Show a notice when an agent is not connected".
    static let enabledKey = "agentConnectNotice.enabled"

    /// One agent's files, read once. The result holds only the pieces Rafu
    /// could read.
    typealias Reader =
        @MainActor (ConductorCLIID, _ includeTools: Bool) async -> [AgentSetupPiece:
        AgentSetupPieceState]
    /// The cached state of one piece; no file read.
    typealias Cache = @MainActor (ConductorCLIID, AgentSetupPiece) -> AgentSetupPieceState?

    /// The open notice of each terminal, by terminal controller id.
    private(set) var notices: [UUID: AgentConnectNotice] = [:]
    private(set) var shown: Set<String>
    /// The Settings switch. Off removes every open notice.
    var enabled: Bool {
        didSet {
            defaults.set(enabled, forKey: Self.enabledKey)
            if !enabled { notices = [:] }
        }
    }
    /// The Connect the Agents pane of window `owner` should start.
    var connectRequest: AgentConnectRequest?

    /// False until app launch calls `activate()`: a test process that makes
    /// terminals never reads the real agent files through `shared`.
    @ObservationIgnored private(set) var isActive: Bool
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let reader: Reader
    @ObservationIgnored private let cache: Cache
    /// The current check of each terminal; a newer edge wins.
    @ObservationIgnored private var checks: [UUID: UUID] = [:]
    @ObservationIgnored private var owners: [UUID: WeakOwner] = [:]
    /// Records the agents that start in a Rafu terminal, for the notice
    /// after an update. Uses the same defaults as the shown keys.
    @ObservationIgnored private let usage: AgentSetupMemory

    private final class WeakOwner {
        weak var session: WorkspaceSession?
        init(_ session: WorkspaceSession?) { self.session = session }
    }

    init(
        isActive: Bool = false,
        defaults: UserDefaults = .standard,
        reader: @escaping Reader = { cli, includeTools in
            await AgentIntegrationStatusStore.shared.refresh(cli, includeTools: includeTools)
        },
        cache: @escaping Cache = { cli, piece in
            AgentIntegrationStatusStore.shared.pieceState(piece, for: cli)
        }
    ) {
        self.isActive = isActive
        self.defaults = defaults
        self.reader = reader
        self.cache = cache
        usage = AgentSetupMemory(defaults: defaults)
        shown = Set(defaults.stringArray(forKey: Self.shownKey) ?? [])
        enabled = defaults.object(forKey: Self.enabledKey) as? Bool ?? true
    }

    /// App launch. Reads nothing.
    func activate() { isActive = true }

    var hasShownKeys: Bool { !shown.isEmpty }

    func notice(for terminalID: UUID) -> AgentConnectNotice? { notices[terminalID] }

    // MARK: - The agent edge

    /// A terminal's agent changed: `cli` started, or (`nil`) the agent
    /// ended. `isCurrent` is asked after the read: the agent may have ended
    /// meanwhile.
    func agentChanged(
        terminalID: UUID, to cli: ConductorCLIID?, isEnsemble: Bool, hasProfile: Bool,
        owner: WorkspaceSession?, isCurrent: @escaping @MainActor () -> Bool = { true }
    ) {
        guard let cli else {
            agentEnded(terminalID: terminalID)
            return
        }
        guard isActive else { return }
        // The update notice lists only agents used on this Mac.
        usage.noteUsed(cli)
        if notices[terminalID]?.cli == cli { return }
        notices[terminalID] = nil
        checks[terminalID] = nil
        clearConnectedKeys()
        let needs = gate(cli: cli, isEnsemble: isEnsemble, hasProfile: hasProfile)
        guard !needs.isEmpty,
            !AgentConnectNoticePolicy.allInPlace(
                cli: cli, needs: needs, cached: { cache(cli, $0) })
        else { return }
        let check = UUID()
        checks[terminalID] = check
        owners[terminalID] = WeakOwner(owner)
        Task {
            await runCheck(
                check, terminalID: terminalID, cli: cli, needs: needs, isEnsemble: isEnsemble,
                hasProfile: hasProfile, isCurrent: isCurrent)
        }
    }

    /// The work of `agentChanged` after the gate; tests await it through
    /// `checkNow`.
    private func runCheck(
        _ check: UUID, terminalID: UUID, cli: ConductorCLIID, needs: [AgentConnectNeed],
        isEnsemble: Bool, hasProfile: Bool, isCurrent: @MainActor () -> Bool
    ) async {
        let states = await reader(cli, needs.contains(.tools))
        guard checks[terminalID] == check, isCurrent() else { return }
        checks[terminalID] = nil
        // The switch, the shown keys or another terminal may have changed
        // during the read.
        let still = gate(cli: cli, isEnsemble: isEnsemble, hasProfile: hasProfile)
        guard
            let notice = AgentConnectNoticePolicy.decide(
                cli: cli, needs: needs.filter(still.contains), states: states)
        else { return }
        notices[terminalID] = notice
    }

    /// The edge, awaited: for tests.
    func checkNow(
        terminalID: UUID, cli: ConductorCLIID, isEnsemble: Bool, hasProfile: Bool = false
    ) async {
        guard isActive else { return }
        notices[terminalID] = nil
        clearConnectedKeys()
        let needs = gate(cli: cli, isEnsemble: isEnsemble, hasProfile: hasProfile)
        guard !needs.isEmpty,
            !AgentConnectNoticePolicy.allInPlace(
                cli: cli, needs: needs, cached: { cache(cli, $0) })
        else { return }
        let check = UUID()
        checks[terminalID] = check
        await runCheck(
            check, terminalID: terminalID, cli: cli, needs: needs, isEnsemble: isEnsemble,
            hasProfile: hasProfile, isCurrent: { true })
    }

    /// The needs not shown yet and not open in another terminal: one key
    /// shows in one terminal only.
    private func gate(cli: ConductorCLIID, isEnsemble: Bool, hasProfile: Bool)
        -> [AgentConnectNeed]
    {
        let open = Set(notices.values.flatMap(\.keys).map(\.rawValue))
        return AgentConnectNoticePolicy.unshownNeeds(
            cli: cli, isEnsemble: isEnsemble, hasProfile: hasProfile,
            shown: shown.union(open), enabled: enabled)
    }

    /// The agent ended or the terminal closed: its notice goes.
    func agentEnded(terminalID: UUID) {
        notices[terminalID] = nil
        checks[terminalID] = nil
        owners[terminalID] = nil
    }

    // MARK: - Shown keys

    /// The strip is on screen: its keys count as shown from now on.
    func markSeen(terminalID: UUID) {
        guard let notice = notices[terminalID] else { return }
        let keys = notice.keys.map(\.rawValue)
        guard !shown.isSuperset(of: keys) else { return }
        shown.formUnion(keys)
        saveShown()
    }

    /// A key is cleared when its need is in place again, so a later removal
    /// (or a moved app) shows one new notice. Reads the cache only.
    func clearConnectedKeys() {
        let cleared = shown.filter { raw in
            guard let key = AgentConnectNoticeKey(rawValue: raw) else { return false }
            return AgentConnectNoticePolicy.allInPlace(
                cli: key.cli, needs: [key.need], cached: { cache(key.cli, $0) })
        }
        guard !cleared.isEmpty else { return }
        shown.subtract(cleared)
        saveShown()
    }

    /// After an app update: the strip may show one more time for `clis`.
    func forgetShown(for clis: Set<ConductorCLIID>) {
        let cleared = shown.filter { raw in
            AgentConnectNoticeKey(rawValue: raw).map { clis.contains($0.cli) } ?? false
        }
        guard !cleared.isEmpty else { return }
        shown.subtract(cleared)
        saveShown()
    }

    /// "Show Setup Notices Again" in the Agents pane and in Settings.
    func resetShown() {
        guard !shown.isEmpty else { return }
        shown = []
        saveShown()
    }

    private func saveShown() {
        defaults.set(shown.sorted(), forKey: Self.shownKey)
    }

    // MARK: - Actions

    /// Not Now and OK: the strip closes. The keys stay shown.
    func dismiss(terminalID: UUID) {
        markSeen(terminalID: terminalID)
        notices[terminalID] = nil
    }

    /// Don't Show Again: the switch goes off for each agent.
    func dontShowAgain(terminalID: UUID) {
        markSeen(terminalID: terminalID)
        enabled = false
    }

    /// Connect…: the Agents pane of the terminal's window opens that agent's
    /// Setup and builds the reviewed change. The strip stays; it says
    /// "Connected." after the write.
    func connect(terminalID: UUID) {
        guard let notice = notices[terminalID] else { return }
        markSeen(terminalID: terminalID)
        requestConnect(notice.cli, session: owners[terminalID]?.session)
    }

    /// Show Agents in the strip's menu: the pane of the terminal's window.
    func requestShowAgents(terminalID: UUID) {
        if let session = owners[terminalID]?.session {
            session.showNavigator(.agents)
        } else {
            AgentsPaneRouter.showAgentsPane()
        }
    }

    /// The command palette's "Connect <Agent> to Rafu…", and Connect….
    func requestConnect(_ cli: ConductorCLIID, session: WorkspaceSession?) {
        guard let session = session ?? WorkspaceWindowRegistry.shared.frontmostSession() else {
            AgentsPaneRouter.showAgentsPane()
            return
        }
        session.showNavigator(.agents)
        connectRequest = AgentConnectRequest(owner: ObjectIdentifier(session), cli: cli)
    }

    /// The Agents pane of window `owner` takes its request, once.
    func takeConnectRequest(owner: ObjectIdentifier) -> ConductorCLIID? {
        guard let request = connectRequest, request.owner == owner else { return nil }
        connectRequest = nil
        return request.cli
    }
}
