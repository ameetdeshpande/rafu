import Foundation
import RafuCore

/// The account plan of one `terminal_create` for `claude` or `codex`: the
/// node choice to write for the new card, and the question lines when the
/// new agent uses another account than the caller.
struct CanvasAgentProfileCreatePlan: Equatable {
    let kind: AgentProfileKind
    /// The node choice for the new card, or `nil` to follow the defaults.
    let choice: AgentProfileAssignmentStore.Choice?
    /// The new agent's account and the caller's account of that kind.
    let target: CanvasAgentAccount
    let callerAccount: CanvasAgentAccount

    var crossesAccounts: Bool { !target.isSame(as: callerAccount) }
}

extension CanvasAgentProfiles {
    static let unknownProfileReason =
        "No agent profile has this name. ensemble_describe lists the profiles."

    static func unavailableReason(_ name: String) -> String {
        "The profile \(name) is not available (Folder is missing). Tell the user."
    }

    /// The plan, or the reason the call is refused. `nil` when the call
    /// starts no `claude` or `codex` agent.
    func createPlan(
        for call: CanvasAgentToolCall, caller: CanvasAgentCaller
    ) async -> Result<CanvasAgentProfileCreatePlan, CanvasAgentToolError>? {
        guard call.tool == .terminalCreate, let agent = call.agent,
            let kind = AgentProfileKind(rawValue: agent)
        else { return nil }
        let isVoice = caller.provider == CanvasAgentCaller.voiceProvider
        let callerPlace = CanvasAgentProfilePlace(
            board: caller.board, card: caller.card.id, session: caller.session)
        // A voice caller has no node: its account is the default one.
        let callerAccount: CanvasAgentAccount =
            isVoice ? .default : account(at: callerPlace, kind: kind)
        let choice: AgentProfileAssignmentStore.Choice?
        if let name = call.profile {
            guard
                let profile = profiles(of: kind).first(where: {
                    $0.name.caseInsensitiveCompare(name) == .orderedSame
                })
            else {
                return .failure(
                    .invalidArgumentReason(key: "profile", reason: Self.unknownProfileReason))
            }
            guard await folderPresent(profile.configDirectory) else {
                return .failure(
                    .invalidArgumentReason(
                        key: "profile", reason: Self.unavailableReason(profile.name)))
            }
            choice = .profile(profile.id)
        } else if !isVoice, AgentProfileKind(rawValue: caller.provider) == kind {
            switch callerAccount {
            case .default: choice = .default
            case .profile(let id), .missing(let id): choice = .profile(id)
            }
        } else {
            choice = nil
        }
        // The new card has no entry yet: without a choice it follows the
        // board and workspace defaults.
        let inherited: CanvasAgentAccount = {
            let id =
                (assignments.boardChoice(board: caller.board.id, kind: kind)
                ?? assignments.workspaceChoice(
                    workspace: caller.session.canvas.workspace, kind: kind))?
                .profileID
            guard let id else { return .default }
            return profile(id: id) == nil ? .missing(id) : .profile(id)
        }()
        let target: CanvasAgentAccount
        switch choice {
        case nil: target = inherited
        case .default: target = .default
        case .profile(let id): target = profile(id: id) == nil ? .missing(id) : .profile(id)
        }
        return .success(
            CanvasAgentProfileCreatePlan(
                // With no profile on this Mac nothing is written: the new
                // node uses the default account either way.
                kind: kind, choice: profiles.isEmpty ? nil : choice, target: target,
                callerAccount: callerAccount))
    }
}
