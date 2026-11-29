import Foundation
import RafuCore
import RafuWidgetShared
import Testing

@testable import RafuApp

// Widget rows for agent profile accounts (the decision record about agent
// profiles, ADR 0053): the publisher's account rows and fields, the
// unchanged bytes on a Mac with no profile, and the Board, Rings, dots and
// By day choices. Synthetic data only: nothing here reads `~`, a Keychain
// or the network.

private let accountNow = Date(timeIntervalSince1970: 1_800_000_000)
private let personalID = UUID(uuidString: "1A2B3C4D-0000-4000-8000-000000000001")!
private let workID = UUID(uuidString: "9F8E7D6C-0000-4000-8000-000000000002")!

private func codexSnapshot(_ fiveHour: Double, _ week: Double, profile: UUID? = nil)
    -> UsageSnapshot
{
    var snapshot = UsageSnapshot(
        providerID: .codex,
        windows: [
            UsageWindow(label: "5h", percent: fiveHour, tokens: nil, resetsAt: nil),
            UsageWindow(label: "7d", percent: week, tokens: nil, resetsAt: nil),
        ],
        costLine: nil, identity: "someone@example.com", source: .localReport)
    snapshot.accountID = profile.map { UsageAccountID(provider: .codex, profileID: $0) }
    return snapshot
}

private func claudeTokens(profile: UUID?) -> UsageSnapshot {
    var snapshot = UsageSnapshot(
        providerID: .claude,
        windows: [
            UsageWindow(label: "5h", percent: nil, tokens: 120_000, resetsAt: nil),
            UsageWindow(label: "7d", percent: nil, tokens: 1_400_000, resetsAt: nil),
        ],
        costLine: nil, identity: nil, source: .localEstimate)
    snapshot.accountID = profile.map { UsageAccountID(provider: .claude, profileID: $0) }
    return snapshot
}

private func row(
    _ snapshot: UsageSnapshot, label: String, symbol: String? = nil, emoji: String? = nil,
    tint: String? = nil
) -> WidgetSnapshotPublisher.AccountRow {
    WidgetSnapshotPublisher.AccountRow(
        snapshot: snapshot, observedAt: accountNow, label: label, symbol: symbol, emoji: emoji,
        tintHex: tint)
}

private func widgetProvider(
    _ id: String, used: Double?, label: String? = nil, tokens: String? = nil
) -> WidgetUsageSnapshot.Provider {
    WidgetUsageSnapshot.Provider(
        id: id, displayName: id.hasPrefix("codex") ? "Codex" : "Claude", observedAt: accountNow,
        isStale: false,
        windows: used.map {
            [
                WidgetUsageSnapshot.Window(
                    label: "7d", usedPercent: $0, resetsAt: accountNow.addingTimeInterval(86_400),
                    windowMinutes: 10_080)
            ]
        } ?? [],
        source: tokens == nil ? "localReport" : "localEstimate", tokenSummary: tokens,
        accountLabel: label)
}

private func widgetSnapshot(_ providers: [WidgetUsageSnapshot.Provider]) -> WidgetUsageSnapshot {
    WidgetUsageSnapshot(
        writtenAt: accountNow, displayMode: "used", palette: "color", isSample: false,
        providers: providers)
}

@Suite struct WidgetAccountRowsTests {
    // MARK: Publisher

    @Test func aMacWithNoProfileWritesTheSameBytesAsBefore() throws {
        let claude = UsageSnapshot(
            providerID: .claude,
            windows: [
                UsageWindow(
                    label: "7d", percent: 41, tokens: nil,
                    resetsAt: accountNow.addingTimeInterval(3_600), windowMinutes: 10_080)
            ],
            costLine: nil, identity: nil)
        let snapshot = WidgetSnapshotPublisher.makeSnapshot(
            snapshots: [claude], observedAt: [.claude: accountNow], stale: [], mode: .used,
            palette: .color, now: accountNow)
        let json = String(decoding: try WidgetSnapshotStore.encode(snapshot), as: UTF8.self)
        // Made from the encoder before account fields existed.
        let fixture =
            #"{"displayMode":"used","isSample":false,"palette":"color","providers":[{"displayName":"Claude","id":"claude","isStale":false,"observedAt":"2027-01-15T08:00:00Z","source":"unspecified","windows":[{"label":"7d","resetsAt":"2027-01-15T09:00:00Z","usedPercent":41,"windowMinutes":10080}]}],"version":3,"writtenAt":"2027-01-15T08:00:00Z"}"#
        #expect(json == fixture)
        #expect(snapshot.version == 3)
    }

    @Test func profileRowsFollowTheirProviderAndTheDefaultSaysDefault() {
        let snapshot = WidgetSnapshotPublisher.makeSnapshot(
            snapshots: [claudeTokens(profile: nil), codexSnapshot(30, 10)],
            observedAt: [:], stale: [], mode: .used, palette: .color, now: accountNow,
            accounts: [
                row(
                    codexSnapshot(80, 20, profile: personalID), label: "Personal",
                    symbol: "house.fill", tint: "#7CC08A"),
                row(claudeTokens(profile: workID), label: "Work", emoji: "🧪"),
            ])

        #expect(
            snapshot.providers.map(\.id) == [
                "claude", "claude.9f8e7d6c", "codex", "codex.1a2b3c4d",
            ])
        #expect(
            snapshot.providers.map(\.accountLabel) == ["Default", "Work", "Default", "Personal"])
        #expect(snapshot.providers[1].accountEmoji == "🧪")
        #expect(snapshot.providers[1].tokenSummary == "5h 120K tok · 7d 1.4M tok")
        #expect(snapshot.providers[3].accountSymbol == "house.fill")
        #expect(snapshot.providers[3].accountTintHex == "#7CC08A")
        #expect(snapshot.providers[3].title == "Codex · Personal")
        #expect(snapshot.providers[3].accountMark == .symbol("house.fill", tintHex: "#7CC08A"))
    }

    @Test func profileRowsOfAProviderWithNoDefaultRowComeLast() {
        let snapshot = WidgetSnapshotPublisher.makeSnapshot(
            snapshots: [claudeTokens(profile: nil)], observedAt: [:], stale: [], mode: .used,
            palette: .color, now: accountNow,
            accounts: [row(codexSnapshot(50, 5, profile: personalID), label: "Codex 1")])
        #expect(snapshot.providers.map(\.id) == ["claude", "codex.1a2b3c4d"])
        // Claude has no profile row, so its default row carries no label.
        #expect(snapshot.providers[0].accountLabel == nil)
    }

    @Test func namesOffWritesNumbersAndNoIconKeysAndNoEmailOrPath() throws {
        let snapshot = WidgetSnapshotPublisher.makeSnapshot(
            snapshots: [codexSnapshot(30, 10)], observedAt: [:], stale: [], mode: .used,
            palette: .color, now: accountNow,
            accounts: [row(codexSnapshot(80, 20, profile: personalID), label: "Codex 1")])
        let json = String(decoding: try WidgetSnapshotStore.encode(snapshot), as: UTF8.self)
        #expect(json.contains("\"accountLabel\":\"Codex 1\""))
        #expect(!json.contains("accountSymbol"))
        #expect(!json.contains("accountEmoji"))
        #expect(!json.contains("accountTintHex"))
        #expect(!json.contains("@"))
        #expect(!json.contains("/Users/"))
        #expect(!json.contains("\\/Users\\/"))
    }

    @MainActor @Test func accountRowFromACardUsesTheThemeHexAndDropsTheIconWhenNamesAreOff()
        throws
    {
        let icon = try #require(AgentProfileIcon(kind: .symbol, value: "star.fill", tint: "info"))
        let card = UsageProviderCardModel(
            snapshot: codexSnapshot(10, 1, profile: personalID), observedAt: accountNow,
            isStale: false, hasNetworkConsent: false)
        let theme = RafuThemeCatalog.indigo
        let named = WidgetSnapshotPublisher.accountRow(
            UsageAccountCardModel(
                account: card.snapshot.account, label: "Personal", icon: icon, card: card),
            theme: theme)
        #expect(named.symbol == "star.fill")
        #expect(named.tintHex == (theme.ui.info ?? RafuTheme.defaultInfoHex))
        let unnamed = WidgetSnapshotPublisher.accountRow(
            UsageAccountCardModel(
                account: card.snapshot.account, label: "Codex 1", icon: nil, card: card),
            theme: theme)
        #expect(unnamed.symbol == nil && unnamed.emoji == nil && unnamed.tintHex == nil)
    }

    @Test func fingerprintFollowsAccountFieldsOnly() {
        let plain = WidgetSnapshotPublisher.makeSnapshot(
            snapshots: [codexSnapshot(30, 10)], observedAt: [:], stale: [], mode: .used,
            palette: .color, now: accountNow)
        #expect(!WidgetSnapshotPublisher.fingerprint(plain).contains("Default"))
        func withLabel(_ label: String) -> String {
            WidgetSnapshotPublisher.fingerprint(
                WidgetSnapshotPublisher.makeSnapshot(
                    snapshots: [codexSnapshot(30, 10)], observedAt: [:], stale: [], mode: .used,
                    palette: .color, now: accountNow,
                    accounts: [row(codexSnapshot(80, 20, profile: personalID), label: label)]))
        }
        #expect(withLabel("Personal") != withLabel("Codex 1"))
    }

    @Test func anOlderVersionThreeFileWithNoAccountKeysDecodes() throws {
        let json =
            #"{"displayMode":"used","isSample":false,"palette":"color","providers":[{"displayName":"Codex","id":"codex","isStale":false,"observedAt":"2027-01-15T08:00:00Z","windows":[]}],"version":3,"writtenAt":"2027-01-15T08:00:00Z"}"#
        let snapshot = try #require(WidgetSnapshotStore.decodeSupported(Data(json.utf8)))
        #expect(snapshot.providers.first?.accountLabel == nil)
        #expect(snapshot.providers.first?.title == "Codex")
        #expect(!snapshot.hasAccountRows)
    }

    // MARK: Widgets

    @Test func slotsKeepTheOldOrderWithNoAccountRows() {
        let snapshot = widgetSnapshot([
            widgetProvider("claude", used: 10), widgetProvider("codex", used: 90),
            widgetProvider("cursor", used: 95),
        ])
        #expect(snapshot.rows(forSlots: 2).map(\.id) == ["claude", "codex"])
    }

    @Test func slotsTakeTheTwoMostConstrainedAccountsInSnapshotOrder() {
        let snapshot = widgetSnapshot([
            widgetProvider("claude", used: 10, label: "Default"),
            widgetProvider("claude.9f8e7d6c", used: nil, label: "Work", tokens: "5h 1K tok"),
            widgetProvider("codex", used: 60, label: "Default"),
            widgetProvider("codex.1a2b3c4d", used: 85, label: "Personal"),
        ])
        #expect(snapshot.rows(forSlots: 2).map(\.id) == ["codex", "codex.1a2b3c4d"])
        #expect(snapshot.rows(forSlots: 1).map(\.id) == ["codex.1a2b3c4d"])

        let rings = WidgetRingsPresentation.make(
            snapshot: snapshot, now: accountNow, maxProviders: 2)
        guard case .providers(let cards) = rings.content else {
            Issue.record("expected cards")
            return
        }
        #expect(cards.map(\.displayName) == ["Codex · Default", "Codex · Personal"])
        #expect(rings.accessibilityLabel.contains("Codex · Personal"))
    }

    @Test func tiesKeepTheSnapshotOrder() {
        let snapshot = widgetSnapshot([
            widgetProvider("codex", used: 50, label: "Default"),
            widgetProvider("codex.1a2b3c4d", used: 50, label: "Personal"),
            widgetProvider("codex.9f8e7d6c", used: 50, label: "Work"),
        ])
        #expect(snapshot.rows(forSlots: 2).map(\.id) == ["codex", "codex.1a2b3c4d"])
    }

    @Test func boardShowsOneRowForEachAccountWithItsIcon() throws {
        var personal = widgetProvider("codex.1a2b3c4d", used: 40, label: "Personal")
        personal.accountEmoji = "🏠"
        let snapshot = widgetSnapshot([
            widgetProvider("codex", used: 20, label: "Default"), personal,
        ])
        let board = WidgetBoardPresentation.make(snapshot: snapshot, now: accountNow)
        guard case .providers(let rows, let hidden) = board.content else {
            Issue.record("expected rows")
            return
        }
        #expect(hidden == 0)
        #expect(rows.map(\.id) == ["codex", "codex.1a2b3c4d"])
        #expect(rows.map(\.displayName) == ["Codex · Default", "Codex · Personal"])
        #expect(rows[0].account == nil)
        #expect(rows[1].account == .emoji("🏠"))
        // Codex rows keep the Codex mark; the neighbour takes the other one.
        #expect(rows[0].shape == .roundedSquare)
        #expect(rows[1].shape == .circle)
    }
}
