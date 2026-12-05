import Foundation
import RafuCore

extension AgentSetupPiece {
    /// The stored name of the piece in `"<agent>.<piece>"` keys.
    nonisolated var storageName: String {
        switch self {
        case .activity: "activity"
        case .tools: "tools"
        case .skills: "skills"
        }
    }

    nonisolated init?(storageName: String) {
        switch storageName {
        case "activity": self = .activity
        case "tools": self = .tools
        case "skills": self = .skills
        default: return nil
        }
    }

    /// Every piece, in the order the words name them.
    nonisolated static let all: [AgentSetupPiece] = [.activity, .tools, .skills]
}

/// Why one agent is in the notice after an update.
nonisolated enum AgentSetupUpdateReason: Equatable, Sendable {
    /// A piece is from an older Rafu (or only some hook events have an
    /// entry).
    case olderRafu
    /// A piece was in place in this copy of Rafu and is not now.
    case removed
    /// The agent is installed and used on this Mac, but it was not connected
    /// in this copy of Rafu.
    case notConnectedHere
}

/// One agent in the notice after an update.
nonisolated struct AgentSetupUpdateNeed: Equatable, Sendable {
    let cli: ConductorCLIID
    let reason: AgentSetupUpdateReason
    /// The open pieces, in `AgentSetupPiece.all` order.
    let pieces: [AgentSetupPiece]
    /// Only the other app copy (Rafu or Rafu Lightning) has entries for it.
    var otherCopyName: String? = nil

    /// The stored keys of the open pieces, such as `antigravity.activity`.
    var keys: [String] { pieces.map { AgentSetupUpdatePolicy.key(cli, $0) } }
}

/// The pure rules of the notice after an update: which agents it lists, the
/// "told" key, and the words. No SwiftUI, no file access.
nonisolated enum AgentSetupUpdatePolicy {
    /// `"<agent>.<piece>"`, for example `antigravity.activity`.
    static func key(_ cli: ConductorCLIID, _ piece: AgentSetupPiece) -> String {
        "\(cli.rawValue).\(piece.storageName)"
    }

    /// The agents for the notice, in roster order.
    ///
    /// - A piece from an older Rafu is always open.
    /// - A missing piece is open when it was in place before in this copy
    ///   of Rafu (`wasInPlace`), or when the agent is installed and used on
    ///   this Mac (`installed`, `used`). An agent that is not installed or
    ///   never used gives no notice.
    /// - A piece Rafu could not read is absent from `states` and is never
    ///   open: no false alarm.
    static func needs(
        states: [ConductorCLIID: [AgentSetupPiece: AgentSetupPieceState]],
        wasInPlace: Set<String>,
        installed: Set<ConductorCLIID>,
        used: Set<ConductorCLIID>,
        otherCopyOnly: Set<ConductorCLIID> = [],
        otherCopyName: String? = nil
    ) -> [AgentSetupUpdateNeed] {
        ConductorCLIID.allCases.compactMap { cli in
            guard AgentSetupTarget.target(for: cli) != nil, let read = states[cli] else {
                return nil
            }
            var open: [AgentSetupPiece] = []
            var hasOlder = false
            var hasRemoved = false
            for piece in AgentSetupPiece.all {
                switch read[piece] {
                case .outdated:
                    open.append(piece)
                    hasOlder = true
                case .missing:
                    if wasInPlace.contains(key(cli, piece)) {
                        open.append(piece)
                        hasRemoved = true
                    } else if installed.contains(cli), used.contains(cli) {
                        open.append(piece)
                    }
                case .inPlace, .checking, nil:
                    break
                }
            }
            guard !open.isEmpty else { return nil }
            let reason: AgentSetupUpdateReason =
                hasOlder ? .olderRafu : hasRemoved ? .removed : .notConnectedHere
            return AgentSetupUpdateNeed(
                cli: cli, reason: reason, pieces: open,
                otherCopyName: otherCopyOnly.contains(cli) ? otherCopyName : nil)
        }
    }

    /// The needs for the alert sheet. An agent that the person disconnected
    /// on purpose (`disconnected`) stays out of it, unless a piece is from an
    /// older Rafu: that piece still needs a review. The card in the Agents
    /// pane takes the full list.
    static func alertNeeds(
        _ needs: [AgentSetupUpdateNeed], disconnected: Set<ConductorCLIID>
    ) -> [AgentSetupUpdateNeed] {
        needs.filter { !disconnected.contains($0.cli) || $0.reason == .olderRafu }
    }

    /// The stored "told" value: the version and the sorted open keys. The
    /// alert shows one time for each value.
    static func toldValue(version: String, needs: [AgentSetupUpdateNeed]) -> String {
        version + "|" + needs.flatMap(\.keys).sorted().joined(separator: ",")
    }

    /// Whether this launch looks for agent connections to update: the first
    /// launch of a new version, or the first launch of a build with this
    /// check when an agent was connected before (an update from a build that
    /// did not store its version).
    static func shouldCheck(_ change: AppVersionChangeKind, hadConnectedAgent: Bool) -> Bool {
        switch change {
        case .update: true
        case .firstRecordedLaunch: hadConnectedAgent
        case .unchanged: false
        }
    }

    // MARK: - Words

    static func alertTitle(version: String) -> String {
        "Rafu was updated to version \(version)."
    }

    static func alertBody(_ needs: [AgentSetupUpdateNeed]) -> String {
        let count = needs.count
        let lead =
            needs.allSatisfy({ $0.reason == .olderRafu })
            ? (count == 1
                ? "1 agent connection is from an older Rafu. Review the changes to update it."
                : "\(count) agent connections are from an older Rafu. Review the changes to update them.")
            : (count == 1
                ? "1 agent connection needs a review. Review the changes to update it."
                : "\(count) agent connections need a review. Review the changes to update them.")
        let lines = needs.map { "• " + line($0) }
        return ([lead, ""] + lines).joined(separator: "\n")
    }

    static let reviewButton = "Review…"
    static let laterButton = "Later"

    static let cardTitle = "Update your agent connections"
    static let cardMessage =
        "Rafu was updated. These agents need a new connection. You review each change."
    static let updateButton = "Update…"
    static let reviewAllButton = "Review All…"

    /// The card line of one agent from its live piece states: "from an
    /// older Rafu" when a piece is outdated, else "not connected in this
    /// copy of Rafu".
    static func cardLine(
        _ cli: ConductorCLIID, pieces: [AgentSetupPieceState], otherCopyName: String?
    ) -> String {
        let reason: AgentSetupUpdateReason =
            pieces.contains(.outdated) ? .olderRafu : .notConnectedHere
        return line(
            AgentSetupUpdateNeed(
                cli: cli, reason: reason, pieces: [], otherCopyName: otherCopyName))
    }

    /// "Antigravity: not connected in this copy of Rafu. Connected to Rafu
    /// Lightning only."
    static func line(_ need: AgentSetupUpdateNeed) -> String {
        let name = need.cli.displayName
        var text =
            switch need.reason {
            case .olderRafu: "\(name): from an older Rafu"
            case .removed: "\(name): was connected, now not connected"
            case .notConnectedHere: "\(name): not connected in this copy of Rafu"
            }
        text += "."
        if let other = need.otherCopyName { text += " Connected to \(other) only." }
        return text
    }
}

/// The version change as the update check reads it. A small mirror of
/// `AppVersionChange`, so the pure rule needs no stored defaults.
nonisolated enum AppVersionChangeKind: Equatable, Sendable {
    case update
    case firstRecordedLaunch
    case unchanged

    init(_ change: AppVersionChange) {
        switch change {
        case .changed: self = .update
        case .firstLaunch: self = .firstRecordedLaunch
        case .unchanged: self = .unchanged
        }
    }
}
