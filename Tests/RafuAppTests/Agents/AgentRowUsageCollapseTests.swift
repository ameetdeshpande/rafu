import Foundation
import RafuCore
import RafuWidgetShared
import Testing

@testable import RafuApp

// Synthetic snapshots only: no test here reads `~`, the network or a Keychain.

private func agy(_ label: String, _ minutes: Int, _ percent: Double) -> UsageWindow {
    UsageWindow(
        label: label, percent: percent, tokens: nil, resetsAt: nil, windowMinutes: minutes)
}

private func agySnapshot(_ windows: [UsageWindow]) -> UsageSnapshot {
    UsageSnapshot(providerID: .antigravity, windows: windows, costLine: nil, identity: nil)
}

@Suite("Agents pane row usage rings: collapse rule and Antigravity")
struct AgentRowUsageCollapseTests {
    @Test func aClaudeOrCodexRowShowsRingsOnlyWhileCollapsed() {
        for cli in [ConductorCLIID.claudeCode, .codex] {
            let account = AgentRowUsage.account(for: cli)
            #expect(AgentRowUsage.agentRowShowsRings(account: account, isExpanded: false))
            #expect(!AgentRowUsage.agentRowShowsRings(account: account, isExpanded: true))
        }
    }

    @Test func antigravityAlwaysShowsOnItsRowBecauseItHasNoDefaultChild() {
        let account = AgentRowUsage.account(for: .antigravity)
        #expect(account == .antigravity)
        #expect(AgentRowUsage.agentRowShowsRings(account: account, isExpanded: false))
        #expect(AgentRowUsage.agentRowShowsRings(account: account, isExpanded: true))
    }

    @Test func anAgentWithNoUsageHasNoAccountAndNoRing() {
        for cli in [ConductorCLIID.openCode, .cline, .kimi, .geminiCLI, .cursor] {
            let account = AgentRowUsage.account(for: cli)
            #expect(account == nil)
            #expect(!AgentRowUsage.agentRowShowsRings(account: account, isExpanded: false))
        }
    }

    @Test func oneAntigravityGroupGivesTheRingsAsUsedPercent() throws {
        // The agy parser already turned "remaining" into used (100 - remaining).
        let value = try #require(
            AgentRowUsage.antigravityValue(
                snapshot: agySnapshot([
                    agy("Gemini 5h", 300, 20), agy("Gemini 7d", 10_080, 55),
                ])))
        #expect(value.fiveHourUsedPercent == 20)
        #expect(value.weeklyUsedPercent == 55)
        #expect(
            AgentRowUsage.spokenValue(value)
                == "5-hour limit 20 percent used. Weekly limit 55 percent used.")
    }

    @Test func severalAntigravityGroupsHaveNoHeadlineSoNoRing() {
        let windows = [
            agy("Gemini 5h", 300, 20), agy("Gemini 7d", 10_080, 55),
            agy("Claude and GPT 5h", 300, 70), agy("Claude and GPT 7d", 10_080, 30),
        ]
        #expect(AgentRowUsage.antigravityValue(snapshot: agySnapshot(windows)) == nil)
    }

    @Test func theAntigravityDesktopReadHasNoFiveHourOrWeeklyWindowSoNoRing() {
        let windows = [
            UsageWindow(label: "Gemini Models", percent: 40, tokens: nil, resetsAt: nil),
            UsageWindow(label: "Claude and GPT", percent: 10, tokens: nil, resetsAt: nil),
        ]
        #expect(AgentRowUsage.antigravityValue(snapshot: agySnapshot(windows)) == nil)
        #expect(AgentRowUsage.antigravityValue(snapshot: nil) == nil)
    }

    @Test func antigravityWithOneWindowShowsOneRingNotAMadeUpZero() throws {
        let value = try #require(
            AgentRowUsage.antigravityValue(snapshot: agySnapshot([agy("Gemini 7d", 10_080, 12)])))
        #expect(value.fiveHourUsedPercent == nil)
        #expect(AgentRowUsage.spokenValue(value) == "Weekly limit 12 percent used.")
    }

    @Test func antigravityUsesOnlyItsOwnProviderSnapshot() {
        let claude = UsageSnapshot(
            providerID: .claude, windows: [agy("5h", 300, 10)], costLine: nil, identity: nil)
        #expect(
            AgentRowUsage.value(
                account: .antigravity, providerSnapshots: [claude], accountSnapshots: []) == nil)
    }
}
