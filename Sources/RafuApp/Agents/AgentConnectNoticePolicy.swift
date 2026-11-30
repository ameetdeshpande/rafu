import Foundation

/// What a "not connected" notice is about. One agent can have two:
///
/// - `setup`: Rafu's activity hooks and Rafu's skills (each agent with
///   something to connect, in any Rafu terminal).
/// - `tools`: Rafu's tool entry in Antigravity's tool file (Antigravity, in an
///   Ensemble terminal only; the incident the notice is for).
///
/// Connect from either does the one combined Connect of the Agents pane.
nonisolated enum AgentConnectNeed: String, CaseIterable, Sendable {
    case setup
    case tools

    /// The pieces of `cli` this need covers, in the order the text names
    /// them.
    func pieces(for cli: ConductorCLIID) -> [AgentSetupPiece] {
        guard let target = AgentSetupTarget.target(for: cli) else { return [] }
        switch self {
        case .setup:
            var pieces: [AgentSetupPiece] = []
            if target.hookProvider != nil { pieces.append(.activity) }
            if target.skillDestination != nil { pieces.append(.skills) }
            return pieces
        case .tools:
            return target.hasToolEntry ? [.tools] : []
        }
    }
}

/// The "shown" unit: one agent, one need, on this Mac (one app variant).
/// Stored as `"<cli>.<need>"`, for example `antigravity.tools`.
nonisolated struct AgentConnectNoticeKey: Hashable, Sendable {
    let cli: ConductorCLIID
    let need: AgentConnectNeed

    var rawValue: String { "\(cli.rawValue).\(need.rawValue)" }

    init(cli: ConductorCLIID, need: AgentConnectNeed) {
        self.cli = cli
        self.need = need
    }

    init?(rawValue: String) {
        let parts = rawValue.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 2, let cli = ConductorCLIID(rawValue: String(parts[0])),
            let need = AgentConnectNeed(rawValue: String(parts[1]))
        else { return nil }
        self.init(cli: cli, need: need)
    }
}

/// One notice for one terminal: the agent, the needs it covers (tools
/// first), and the open pieces it read. A pure value: the words are
/// computed from it.
nonisolated struct AgentConnectNotice: Equatable, Sendable {
    let cli: ConductorCLIID
    let needs: [AgentConnectNeed]
    /// Only pieces that are `.missing` or `.outdated`.
    let openPieces: [AgentSetupPiece: AgentSetupPieceState]

    var keys: [AgentConnectNoticeKey] { needs.map { .init(cli: cli, need: $0) } }

    var text: String { AgentConnectNoticePolicy.text(for: self) }

    /// "Update…" when every open piece is for an older Rafu, else
    /// "Connect…".
    var actionTitle: String {
        openPieces.values.allSatisfy { $0 == .outdated } ? "Update…" : "Connect…"
    }

    /// The words after a Connect while the agent still runs here.
    var connectedText: String { AgentConnectNoticePolicy.connectedText(for: self) }

    var accessibilityLabel: String { "Setup notice, \(cli.displayName)" }
}

/// The pure rules of the agent connect notice: which needs a terminal can
/// have (before any file read), which of them are open (after one read), and
/// the words. No SwiftUI, no file access.
nonisolated enum AgentConnectNoticePolicy {
    /// The needs a terminal can have, tools first. Empty for an agent with
    /// nothing to connect, and for a terminal that runs with an agent
    /// profile: hooks are read from the default folder only, so a profile
    /// session would get a wrong answer.
    static func candidateNeeds(cli: ConductorCLIID, isEnsemble: Bool, hasProfile: Bool)
        -> [AgentConnectNeed]
    {
        guard !hasProfile, AgentSetupTarget.target(for: cli) != nil else { return [] }
        var needs: [AgentConnectNeed] = []
        if isEnsemble, !AgentConnectNeed.tools.pieces(for: cli).isEmpty { needs.append(.tools) }
        if !AgentConnectNeed.setup.pieces(for: cli).isEmpty { needs.append(.setup) }
        return needs
    }

    /// The needs that the gate lets through: the switch is on and the key
    /// was not shown. Each one that fails stops before any file read.
    static func unshownNeeds(
        cli: ConductorCLIID, isEnsemble: Bool, hasProfile: Bool,
        shown: Set<String>, enabled: Bool
    ) -> [AgentConnectNeed] {
        guard enabled else { return [] }
        return candidateNeeds(cli: cli, isEnsemble: isEnsemble, hasProfile: hasProfile).filter {
            !shown.contains(AgentConnectNoticeKey(cli: cli, need: $0).rawValue)
        }
    }

    /// True when the cached states say every piece of `needs` is in place:
    /// then Rafu reads no file at this agent start.
    static func allInPlace(
        cli: ConductorCLIID, needs: [AgentConnectNeed],
        cached: (AgentSetupPiece) -> AgentSetupPieceState?
    ) -> Bool {
        needs.allSatisfy { need in
            need.pieces(for: cli).allSatisfy { cached($0) == .inPlace }
        }
    }

    /// The notice for `needs` from one read. A piece that is absent from
    /// `states` (unknown, or Rafu could not read it) never makes a need
    /// open: no false alarm.
    static func decide(
        cli: ConductorCLIID, needs: [AgentConnectNeed],
        states: [AgentSetupPiece: AgentSetupPieceState]
    ) -> AgentConnectNotice? {
        var openNeeds: [AgentConnectNeed] = []
        var open: [AgentSetupPiece: AgentSetupPieceState] = [:]
        for need in needs {
            var isOpen = false
            for piece in need.pieces(for: cli) {
                guard let state = states[piece], state == .missing || state == .outdated else {
                    continue
                }
                open[piece] = state
                isOpen = true
            }
            if isOpen { openNeeds.append(need) }
        }
        guard !openNeeds.isEmpty else { return nil }
        return AgentConnectNotice(cli: cli, needs: openNeeds, openPieces: open)
    }

    // MARK: - Words

    static func text(for notice: AgentConnectNotice) -> String {
        let name = notice.cli.displayName
        let open = notice.openPieces
        let tools = open[.tools]
        let others = open.filter { $0.key != .tools }
        if let tools, others.isEmpty {
            return tools == .outdated
                ? "Rafu's entry in \(name)'s tool file points at another copy of the app. Update it to use this Ensemble."
                : "\(name) has no Rafu tools here. It cannot use this Ensemble or its links until you connect them."
        }
        if tools != nil {
            let parts = [AgentSetupPiece.tools, .activity, .skills].compactMap { piece in
                open[piece].map { missingPhrase(piece, $0) }
            }
            return "\(name) is not connected to Rafu: \(parts.joined(separator: ", "))."
        }
        if open[.activity] == .outdated, open[.skills] == nil {
            return
                "\(name) has Rafu hooks from an older Rafu. Update them, so Rafu can tell \(name) when Ensemble messages wait."
        }
        if open[.activity] != nil {
            return open[.skills] == nil
                ? "Rafu cannot show \(name) activity. Connect it to see Working, Needs you and Done."
                : "Rafu cannot show \(name) activity, and \(name) has no Rafu skills. Connect it to see Working, Needs you and Done."
        }
        return open[.skills] == .outdated
            ? "\(name) has Rafu skills from an older Rafu. Update them."
            : "\(name) has no Rafu skills. Connect it to install them."
    }

    private static func missingPhrase(_ piece: AgentSetupPiece, _ state: AgentSetupPieceState)
        -> String
    {
        switch (piece, state) {
        case (.tools, .outdated): "its tool entry is for another copy of Rafu"
        case (.tools, _): "no Ensemble tools"
        case (.activity, .outdated): "older Rafu hooks"
        case (.activity, _): "no activity state"
        case (.skills, .outdated): "older Rafu skills"
        case (.skills, _): "no Rafu skills"
        }
    }

    static func connectedText(for notice: AgentConnectNotice) -> String {
        let name = notice.cli.displayName
        if notice.openPieces[.tools] != nil {
            return "Connected. Start \(name) again in this terminal to use Rafu's tools."
        }
        if notice.openPieces[.activity] != nil {
            return "Connected. Start a new \(name) session to see activity."
        }
        return "Connected. Rafu's skills are installed."
    }
}
