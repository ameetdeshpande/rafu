import Foundation
import RafuCore

/// The agent profile badge of a terminal node: words, an icon or a warning
/// symbol, help text and a VoiceOver label. Never colour alone. Pure.
nonisolated struct CanvasAgentProfileBadge: Equatable, Sendable {
    /// What the badge draws before its text.
    enum Mark: Equatable, Sendable {
        case icon(AgentProfileIcon)
        case warning
    }

    /// How much of the badge fits in the header.
    enum Fit: Equatable, Sendable {
        case full
        case markOnly
        case hidden
    }

    /// One kind's state in the node.
    struct Entry: Equatable, Sendable {
        let kind: AgentProfileKind
        let resolution: AgentProfileAssignmentStore.Resolution
        /// The resolved profile, when it is in the list.
        let profile: AgentProfile?
        /// The profile the running agent got: `nil` when the launcher never
        /// asked; `.some(nil)` for the default account.
        let inUse: AgentProfile??
    }

    static let warningSymbol = "exclamationmark.triangle"
    static let removedText = "Profile removed"
    static let removedHelp = "Select a profile for this node."

    /// The on-screen header width below which the badge shows its mark only,
    /// and the width below which it is not shown. Both are larger than the
    /// agent pill's elapsed-time rule, so the badge drops before the title has
    /// to truncate.
    static let minimumFullWidth: Double = 380
    static let minimumMarkWidth: Double = 280

    let text: String
    let mark: Mark
    let help: String
    let accessibilityLabel: String

    /// How much of the badge to draw for a header of `cardWidth` board
    /// points at `scale`.
    static func fit(cardWidth: Double, scale: Double) -> Fit {
        let width = cardWidth * scale
        if width >= minimumFullWidth { return .full }
        if width >= minimumMarkWidth { return .markOnly }
        return .hidden
    }

    /// The badge, or `nil` when each kind uses the default account and no
    /// change waits. The kind that runs in the node comes first; else Claude
    /// Code, then Codex.
    static func make(entries: [Entry], runningKind: AgentProfileKind?, home: String)
        -> CanvasAgentProfileBadge?
    {
        let shown = entries.filter(isShown)
        guard !shown.isEmpty else { return nil }
        let primary = shown.first { $0.kind == runningKind } ?? shown[0]
        let text = Self.text(primary)
        let help = shown.map { Self.help($0, home: home) }.joined(separator: "\n")
        let mark: Mark =
            primary.resolution.profileID != nil && primary.profile == nil
            ? .warning : .icon(primary.profile?.icon ?? AgentProfileIcon.fallback)
        return CanvasAgentProfileBadge(
            text: text, mark: mark, help: help,
            accessibilityLabel: "Agent profile \(text)")
    }

    private static func isShown(_ entry: Entry) -> Bool {
        entry.resolution != .default || pending(entry) != nil
    }

    /// The name of the account a running agent uses and the name of the one
    /// that waits, when the two differ.
    private static func pending(_ entry: Entry) -> (from: String, to: String)? {
        guard let inUse = entry.inUse else { return nil }
        let used = inUse?.id
        let next = entry.resolution.profileID
        guard used != next else { return nil }
        return (
            inUse?.name ?? "Default", next == nil ? "Default" : entry.profile?.name ?? removedText
        )
    }

    private static func text(_ entry: Entry) -> String {
        if let pending = pending(entry) { return "\(pending.from) → \(pending.to) at next start" }
        if entry.resolution.profileID != nil, entry.profile == nil { return removedText }
        return entry.profile?.name ?? "Default"
    }

    private static func help(_ entry: Entry, home: String) -> String {
        let agent = entry.kind.displayName
        if entry.resolution.profileID != nil, entry.profile == nil {
            return "\(agent): \(removedText). \(removedHelp)"
        }
        var line: String
        if let profile = entry.profile {
            line =
                "\(agent) in this node uses the profile \(profile.name) (\(abbreviated(profile.configDirectory, home: home)))."
        } else {
            line = "\(agent) in this node uses the default account."
        }
        if case .profile(_, let source) = entry.resolution {
            switch source {
            case .node: break
            case .board: line += " From this board's default."
            case .workspace: line += " From this workspace's default."
            }
        }
        if let pending = pending(entry) {
            line += " The running agent uses \(pending.from); \(pending.to) applies at next start."
        }
        return line
    }

    /// `~/x` for a folder in the home folder.
    static func abbreviated(_ path: String, home: String) -> String {
        let prefix = home.hasSuffix("/") ? home : home + "/"
        return path.hasPrefix(prefix) ? "~/" + path.dropFirst(prefix.count) : path
    }
}
