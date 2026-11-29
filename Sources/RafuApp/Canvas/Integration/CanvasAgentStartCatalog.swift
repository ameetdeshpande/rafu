import Foundation
import RafuCore

/// The agents a person can start on an Ensemble with a chosen account: for
/// each ready agent kind (Claude Code, Codex) its Default account, then its
/// profiles in store order. One list for the board's Add palette, the menu
/// bar's Agent submenu, the command palette and the Agents pane.
///
/// Pure: the caller gives the ready kinds, the profiles and the known
/// statuses, so each title, order and disabled reason is testable.
nonisolated enum CanvasAgentStartCatalog {
    /// One start choice: an agent kind and an account.
    struct Entry: Identifiable, Equatable, Sendable {
        let kind: AgentProfileKind
        /// `nil`: the Default account.
        let profile: AgentProfile?
        /// Why the entry cannot start now ("Signed out"), or `nil`.
        let disabledReason: String?

        /// `agent.claude.default` or `agent.claude.<profile uuid>`.
        var id: String {
            "agent.\(kind.rawValue).\(profile?.id.uuidString ?? "default")"
        }

        var profileName: String { profile?.name ?? "Default" }

        /// "Claude Code · personal-test".
        var title: String { "\(kind.displayName) · \(profileName)" }

        var isEnabled: Bool { disabledReason == nil }
    }

    /// Each ready kind in kind order, then Default, then its profiles in
    /// `profiles` order. A profile whose last check said signed out or
    /// expired is disabled with the status word. An unknown status (not
    /// checked yet, or the check failed) allows a start.
    static func entries(
        readyKinds: Set<AgentProfileKind>, profiles: [AgentProfile],
        statuses: [String: AgentProfileStatus.State]
    ) -> [Entry] {
        AgentProfileKind.allCases.filter(readyKinds.contains).flatMap { kind in
            let accounts: [AgentProfile?] = [nil] + profiles.filter { $0.kind == kind }
            return accounts.map { profile in
                Entry(
                    kind: kind, profile: profile,
                    disabledReason: disabledReason(
                        statuses[statusKey(kind: kind, profile: profile)]))
            }
        }
    }

    /// The status cache key of `AgentProfileChecker.Target.id`.
    static func statusKey(kind: AgentProfileKind, profile: AgentProfile?) -> String {
        if let profile { return "profile:\(profile.id.uuidString)" }
        return "default:\(kind.rawValue)"
    }

    static func disabledReason(_ state: AgentProfileStatus.State?) -> String? {
        guard let state, state == .signedOut || state == .expired else { return nil }
        return AgentProfileStatusPresentation.word(state)
    }

    /// The entries whose agent name or profile name contains `query`
    /// (case-insensitive), in order. An empty query matches every entry.
    static func matches(_ query: String, in entries: [Entry]) -> [Entry] {
        let text = query.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return entries }
        return entries.filter {
            $0.kind.displayName.localizedCaseInsensitiveContains(text)
                || $0.profileName.localizedCaseInsensitiveContains(text)
                || $0.title.localizedCaseInsensitiveContains(text)
        }
    }
}

extension CanvasAgentStartCatalog {
    /// The live list: kinds the agent check found ready, the profile store,
    /// and the Agents pane's last check results.
    @MainActor
    static func live() -> [Entry] {
        let availability = AgentAvailabilityStore.shared
        let ready = Set(
            AgentProfileKind.allCases.filter { availability.option(for: $0.cli)?.isReady == true })
        let model = AgentProfilesModel.shared
        var statuses: [String: AgentProfileStatus.State] = [:]
        for row in model.allRows {
            if let state = model.state(of: row).status?.state { statuses[row.id] = state }
        }
        return entries(
            readyKinds: ready, profiles: CanvasAgentProfiles.current.profiles, statuses: statuses)
    }
}
