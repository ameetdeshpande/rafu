import Foundation
import RafuCore
import Testing

@testable import RafuApp

@Suite("Agent profile badge on a terminal node")
struct CanvasAgentProfileBadgeTests {
    private static let home = "/Users/u"
    private static let personal = AgentProfile(
        kind: .claude, name: "Personal", configDirectory: "/Users/u/.claude-personal",
        icon: AgentProfileIcon(kind: .emoji, value: "🙂"))
    private static let work = AgentProfile(
        kind: .claude, name: "Work gateway", configDirectory: "/Volumes/x/.claude-work")

    private static func entry(
        _ resolution: AgentProfileAssignmentStore.Resolution = .default,
        kind: AgentProfileKind = .claude,
        profile: AgentProfile? = nil, inUse: AgentProfile?? = nil
    ) -> CanvasAgentProfileBadge.Entry {
        .init(kind: kind, resolution: resolution, profile: profile, inUse: inUse)
    }

    @Test("No badge when each kind uses the default account")
    func noBadgeForDefault() {
        #expect(
            CanvasAgentProfileBadge.make(
                entries: [Self.entry(), Self.entry(kind: .codex)], runningKind: nil, home: Self.home
            )
                == nil)
        // The running agent also used the default account: nothing waits.
        #expect(
            CanvasAgentProfileBadge.make(
                entries: [Self.entry(inUse: .some(nil))], runningKind: .claude, home: Self.home)
                == nil)
    }

    @Test("A node profile: name, icon, help with the folder, and a label")
    func nodeProfile() throws {
        let badge = try #require(
            CanvasAgentProfileBadge.make(
                entries: [
                    Self.entry(.profile(Self.personal.id, .node), profile: Self.personal),
                    Self.entry(kind: .codex),
                ], runningKind: nil, home: Self.home))
        #expect(badge.text == "Personal")
        #expect(badge.mark == .icon(Self.personal.icon!))
        #expect(
            badge.help
                == "Claude Code in this node uses the profile Personal (~/.claude-personal).")
        #expect(badge.accessibilityLabel == "Agent profile Personal")
    }

    @Test("A board default says so in the help, and a missing icon uses the fallback")
    func boardDefault() throws {
        let badge = try #require(
            CanvasAgentProfileBadge.make(
                entries: [Self.entry(.profile(Self.work.id, .board), profile: Self.work)],
                runningKind: nil, home: Self.home))
        #expect(badge.mark == .icon(AgentProfileIcon.fallback))
        #expect(badge.help.hasSuffix("From this board's default."))
        #expect(badge.help.contains("/Volumes/x/.claude-work"))
    }

    @Test("A change while an agent runs shows A → B at next start")
    func pending() throws {
        let badge = try #require(
            CanvasAgentProfileBadge.make(
                entries: [
                    Self.entry(
                        .profile(Self.personal.id, .node), profile: Self.personal,
                        inUse: .some(Self.work))
                ], runningKind: .claude, home: Self.home))
        #expect(badge.text == "Work gateway → Personal at next start")
        #expect(badge.accessibilityLabel == "Agent profile Work gateway → Personal at next start")
        let toDefault = try #require(
            CanvasAgentProfileBadge.make(
                entries: [Self.entry(inUse: .some(Self.work))], runningKind: .claude,
                home: Self.home))
        #expect(toDefault.text == "Work gateway → Default at next start")
    }

    @Test("A removed profile shows a warning and the words Profile removed")
    func removed() throws {
        let badge = try #require(
            CanvasAgentProfileBadge.make(
                entries: [Self.entry(.profile(UUID(), .node))], runningKind: nil,
                home: Self.home))
        #expect(badge.text == "Profile removed")
        #expect(badge.mark == .warning)
        #expect(badge.help == "Claude Code: Profile removed. Select a profile for this node.")
    }

    @Test("The running kind comes first")
    func runningKindFirst() throws {
        let codex = AgentProfile(kind: .codex, name: "Codex work", configDirectory: "/c")
        let badge = try #require(
            CanvasAgentProfileBadge.make(
                entries: [
                    Self.entry(.profile(Self.personal.id, .node), profile: Self.personal),
                    Self.entry(.profile(codex.id, .node), kind: .codex, profile: codex),
                ], runningKind: .codex, home: Self.home))
        #expect(badge.text == "Codex work")
        #expect(badge.help.split(separator: "\n").count == 2)
    }

    @Test("The badge drops to its mark, then away, before the title truncates")
    func widthRule() {
        #expect(CanvasAgentProfileBadge.fit(cardWidth: 640, scale: 1) == .full)
        #expect(CanvasAgentProfileBadge.fit(cardWidth: 640, scale: 0.5) == .markOnly)
        #expect(CanvasAgentProfileBadge.fit(cardWidth: 640, scale: 0.3) == .hidden)
        #expect(
            CanvasAgentProfileBadge.minimumMarkWidth > 260,
            "Larger than the agent pill's elapsed-time rule")
    }
}
