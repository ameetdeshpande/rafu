import Foundation
import Observation
import RafuCore

/// Which agent profile an Ensemble terminal node uses, kept on this Mac only.
///
/// A board file (`.rafuensemble`) can be committed, so it holds no profile
/// name and no profile id. The selections live here, in user defaults, the
/// same place as the profile list (`AgentProfileStore`). Three levels; the
/// first that is set wins: the node's own selection, the board's default,
/// the workspace's default. With none, the node uses the default account.
///
/// A stored value is a profile id, or `nil` for an explicit "Default" (so a
/// node can use the default account on a board whose default is a profile).
/// No entry means "follow the next level". The store holds ids only: no
/// name, no folder and no credential.
@Observable
@MainActor
final class AgentProfileAssignmentStore {
    static let key = "ensemble.agentProfileAssignments"
    /// At most this many node entries; the oldest change is dropped first.
    static let nodeLimit = 4_096
    /// At most this many board or workspace defaults each.
    static let defaultLimit = 1_024

    nonisolated enum Source: String, Equatable, Sendable {
        case node
        case board
        case workspace
    }

    nonisolated enum Resolution: Equatable, Sendable {
        /// The default account: set nothing, remove nothing.
        case `default`
        case profile(UUID, Source)

        var profileID: UUID? {
            if case .profile(let id, _) = self { return id }
            return nil
        }
    }

    /// One explicit choice at one level.
    nonisolated enum Choice: Equatable, Sendable {
        case `default`
        case profile(UUID)

        var profileID: UUID? {
            if case .profile(let id) = self { return id }
            return nil
        }
    }

    private struct NodeEntry: Codable, Equatable {
        var board: UUID
        var card: UUID
        var kind: AgentProfileKind
        var profile: UUID?
    }

    private struct BoardEntry: Codable, Equatable {
        var board: UUID
        var kind: AgentProfileKind
        var profile: UUID?
    }

    private struct WorkspaceEntry: Codable, Equatable {
        var workspace: String
        var kind: AgentProfileKind
        var profile: UUID?
    }

    /// Each array is in change order: the newest change is last.
    private struct Stored: Codable, Equatable {
        var nodes: [NodeEntry] = []
        var boards: [BoardEntry] = []
        var workspaces: [WorkspaceEntry] = []
    }

    private var stored: Stored
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let maximumNodes: Int

    /// `nodeLimit` is a test seam; the app uses `AgentProfileAssignmentStore.nodeLimit`.
    init(defaults: UserDefaults = .standard, nodeLimit: Int = AgentProfileAssignmentStore.nodeLimit)
    {
        self.defaults = defaults
        maximumNodes = nodeLimit
        if let data = defaults.data(forKey: Self.key),
            let decoded = try? JSONDecoder().decode(Stored.self, from: data)
        {
            stored = decoded
        } else {
            stored = Stored()
        }
    }

    // MARK: Read

    func nodeChoice(board: CanvasID, card: CanvasCardID, kind: AgentProfileKind) -> Choice? {
        stored.nodes.last {
            $0.board == board.rawValue && $0.card == card.rawValue && $0.kind == kind
        }.map { Self.choice($0.profile) }
    }

    func boardChoice(board: CanvasID, kind: AgentProfileKind) -> Choice? {
        stored.boards.last { $0.board == board.rawValue && $0.kind == kind }
            .map { Self.choice($0.profile) }
    }

    func workspaceChoice(workspace: TerminalGroupWorkspaceKey?, kind: AgentProfileKind)
        -> Choice?
    {
        guard let workspace else { return nil }
        return stored.workspaces.last { $0.workspace == workspace.rawValue && $0.kind == kind }
            .map { Self.choice($0.profile) }
    }

    /// The node's profile: its own choice, else the board's, else the
    /// workspace's, else the default account.
    func resolve(
        node card: CanvasCardID, board: CanvasID, workspace: TerminalGroupWorkspaceKey?,
        kind: AgentProfileKind
    ) -> Resolution {
        let levels: [(Choice?, Source)] = [
            (nodeChoice(board: board, card: card, kind: kind), .node),
            (boardChoice(board: board, kind: kind), .board),
            (workspaceChoice(workspace: workspace, kind: kind), .workspace),
        ]
        for (choice, source) in levels {
            switch choice {
            case nil: continue
            case .default: return .default
            case .profile(let id): return .profile(id, source)
            }
        }
        return .default
    }

    /// How many node entries name the profile. The remove sheet can show it.
    func nodeCount(using profile: UUID) -> Int {
        stored.nodes.count { $0.profile == profile }
    }

    var nodeEntryCount: Int { stored.nodes.count }

    // MARK: Write

    /// Sets the node's own choice; `nil` removes it, so the node follows the
    /// board and workspace defaults again.
    func setNodeChoice(
        _ choice: Choice?, board: CanvasID, card: CanvasCardID, kind: AgentProfileKind
    ) {
        var next = stored
        next.nodes.removeAll {
            $0.board == board.rawValue && $0.card == card.rawValue && $0.kind == kind
        }
        if let choice {
            next.nodes.append(
                NodeEntry(
                    board: board.rawValue, card: card.rawValue, kind: kind,
                    profile: choice.profileID))
            if next.nodes.count > maximumNodes {
                next.nodes.removeFirst(next.nodes.count - maximumNodes)
            }
        }
        commit(next)
    }

    func setBoardChoice(_ choice: Choice?, board: CanvasID, kind: AgentProfileKind) {
        var next = stored
        next.boards.removeAll { $0.board == board.rawValue && $0.kind == kind }
        if let choice {
            next.boards.append(
                BoardEntry(board: board.rawValue, kind: kind, profile: choice.profileID))
            if next.boards.count > Self.defaultLimit {
                next.boards.removeFirst(next.boards.count - Self.defaultLimit)
            }
        }
        commit(next)
    }

    func setWorkspaceChoice(
        _ choice: Choice?, workspace: TerminalGroupWorkspaceKey, kind: AgentProfileKind
    ) {
        var next = stored
        next.workspaces.removeAll { $0.workspace == workspace.rawValue && $0.kind == kind }
        if let choice {
            next.workspaces.append(
                WorkspaceEntry(
                    workspace: workspace.rawValue, kind: kind, profile: choice.profileID))
            if next.workspaces.count > Self.defaultLimit {
                next.workspaces.removeFirst(next.workspaces.count - Self.defaultLimit)
            }
        }
        commit(next)
    }

    /// Removes the node entries of `board` whose card is not in `keeping`.
    func prune(board: CanvasID, keeping cards: Set<CanvasCardID>) {
        let kept = Set(cards.map(\.rawValue))
        var next = stored
        next.nodes.removeAll { $0.board == board.rawValue && !kept.contains($0.card) }
        commit(next)
    }

    /// Removes every node entry and the default of `board`.
    func removeBoard(_ board: CanvasID) {
        var next = stored
        next.nodes.removeAll { $0.board == board.rawValue }
        next.boards.removeAll { $0.board == board.rawValue }
        commit(next)
    }

    // MARK: Storage

    private static func choice(_ profile: UUID?) -> Choice {
        profile.map(Choice.profile) ?? .default
    }

    private func commit(_ next: Stored) {
        guard next != stored else { return }
        stored = next
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        guard let data = try? encoder.encode(stored) else { return }
        defaults.set(data, forKey: Self.key)
    }
}
