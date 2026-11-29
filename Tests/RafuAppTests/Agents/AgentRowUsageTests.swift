import Foundation
import RafuCore
import RafuWidgetShared
import Testing

@testable import RafuApp

// Synthetic snapshots only: no test here reads `~`, the network or a Keychain.

private func window(_ label: String, percent: Double?, tokens: Int? = nil) -> UsageWindow {
    UsageWindow(label: label, percent: percent, tokens: tokens, resetsAt: nil)
}

private func snapshot(
    _ provider: UsageProviderID, profile: UUID? = nil, _ windows: [UsageWindow]
) -> UsageSnapshot {
    var snapshot = UsageSnapshot(
        providerID: provider, windows: windows, costLine: nil, identity: nil)
    snapshot.accountID = profile.map { UsageAccountID(provider: provider, profileID: $0) }
    return snapshot
}

@Suite("Agents pane row usage rings")
struct AgentRowUsageTests {
    @Test func bothPercentsGiveTwoRingsAndOneSpokenValue() throws {
        let value = try #require(
            AgentRowUsage.value(
                snapshot: snapshot(.claude, [window("5h", percent: 42), window("7d", percent: 18)])
            ))
        #expect(value.fiveHourUsedPercent == 42)
        #expect(value.weeklyUsedPercent == 18)
        #expect(!value.hasTerminalRing)
        #expect(
            AgentRowUsage.spokenValue(value)
                == "5-hour limit 42 percent used. Weekly limit 18 percent used.")
    }

    @Test func oneWindowGivesOneRingAndNoMadeUpWeekly() throws {
        let value = try #require(
            AgentRowUsage.value(snapshot: snapshot(.codex, [window("5h", percent: 7)])))
        #expect(value.weeklyUsedPercent == nil)
        #expect(AgentRowUsage.spokenValue(value) == "5-hour limit 7 percent used.")
    }

    @Test func noDataGivesNoRing() {
        #expect(AgentRowUsage.value(snapshot: nil) == nil)
    }

    @Test func anAccountWithoutTheTwoLimitsGivesNoRingAndNotZero() {
        // An organisation or Console sign-in: no 5-hour or weekly window.
        #expect(AgentRowUsage.value(snapshot: snapshot(.claude, [])) == nil)
        #expect(
            AgentRowUsage.value(snapshot: snapshot(.claude, [window("Opus 7d", percent: 30)]))
                == nil)
        // A Claude Code profile with token totals only (no exact percent).
        let tokensOnly = snapshot(
            .claude,
            [window("5h", percent: nil, tokens: 1_000), window("7d", percent: nil, tokens: 9)])
        #expect(AgentRowUsage.value(snapshot: tokensOnly) == nil)
        // A percent that is not a number or out of range counts as absent.
        #expect(
            AgentRowUsage.value(snapshot: snapshot(.codex, [window("5h", percent: .nan)])) == nil)
        #expect(
            AgentRowUsage.value(snapshot: snapshot(.codex, [window("5h", percent: 140)])) == nil)
    }

    @Test func aTrueZeroPercentStillDrawsAndSaysZero() throws {
        let value = try #require(
            AgentRowUsage.value(snapshot: snapshot(.codex, [window("5h", percent: 0)])))
        #expect(AgentRowUsage.spokenValue(value) == "5-hour limit 0 percent used.")
    }

    @Test func aHighPercentAddsAWarningInWords() throws {
        let value = try #require(
            AgentRowUsage.value(snapshot: snapshot(.codex, [window("5h", percent: 91)])))
        #expect(AgentRowUsage.spokenValue(value) == "5-hour limit 91 percent used. Warning.")
    }

    @Test func theDefaultAccountReadsTheProviderSnapshotOfItsAgent() {
        let claude = snapshot(.claude, [window("5h", percent: 10)])
        let codex = snapshot(.codex, [window("5h", percent: 20)])
        #expect(
            AgentRowUsage.snapshot(
                kind: .codex, profileID: nil, providerSnapshots: [claude, codex],
                accountSnapshots: []) == codex)
        #expect(
            AgentRowUsage.snapshot(
                kind: .claude, profileID: nil, providerSnapshots: [codex], accountSnapshots: [])
                == nil)
    }

    @Test func aProfileReadsItsOwnAccountSnapshotAndNeverTheDefault() {
        let personal = UUID()
        let work = UUID()
        let personalSnapshot = snapshot(.claude, profile: personal, [window("5h", percent: 33)])
        let workSnapshot = snapshot(.claude, profile: work, [window("5h", percent: 66)])
        let defaultSnapshot = snapshot(.claude, [window("5h", percent: 99)])
        let accounts = [personalSnapshot, workSnapshot]
        #expect(
            AgentRowUsage.snapshot(
                kind: .claude, profileID: work, providerSnapshots: [defaultSnapshot],
                accountSnapshots: accounts) == workSnapshot)
        // A profile with no data this read has no ring, not the default's.
        #expect(
            AgentRowUsage.snapshot(
                kind: .claude, profileID: UUID(), providerSnapshots: [defaultSnapshot],
                accountSnapshots: accounts) == nil)
        // A profile account of the other agent is not matched.
        #expect(
            AgentRowUsage.snapshot(
                kind: .codex, profileID: work, providerSnapshots: [],
                accountSnapshots: accounts) == nil)
    }

    @Test func aProfileSnapshotIsNotTheDefaultAccount() {
        let profileOnly = snapshot(.claude, profile: UUID(), [window("5h", percent: 50)])
        #expect(
            AgentRowUsage.snapshot(
                kind: .claude, profileID: nil, providerSnapshots: [profileOnly],
                accountSnapshots: []) == nil)
    }
}
