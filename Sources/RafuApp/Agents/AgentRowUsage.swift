import Foundation
import RafuCore
import RafuWidgetShared
import SwiftUI

/// The usage rings of an Agents pane row (an agent, its Default account, or
/// one profile): two concentric rings, the 5-hour window outside and the
/// weekly window inside, from the usage pipeline's last read. Pure rules.
///
/// A row shows no ring when its account has no data, and none when the
/// account has no 5-hour or weekly percent (an organisation or Console
/// sign-in, or a Claude Code profile that has token totals only). It never
/// shows a made-up 0%. The same two rules as the terminal title bar mark.
nonisolated enum AgentRowUsage {
    /// The snapshot of one account: a profile (`profileID`), or the default
    /// account of the agent (`nil`). Default comes from the provider
    /// snapshots, a profile from the account snapshots.
    static func snapshot(
        kind: AgentProfileKind, profileID: UUID?, providerSnapshots: [UsageSnapshot],
        accountSnapshots: [UsageSnapshot]
    ) -> UsageSnapshot? {
        let provider = kind.usageProvider
        if let profileID {
            let account = UsageAccountID(provider: provider, profileID: profileID)
            return accountSnapshots.first { $0.account == account }
        }
        return providerSnapshots.first { $0.providerID == provider && $0.accountID == nil }
    }

    /// The ring numbers, or `nil` when the snapshot has no 5-hour or weekly
    /// percent. The terminal share is never set: it needs a terminal.
    static func value(snapshot: UsageSnapshot?) -> TerminalTitleUsageRingsValue? {
        let value = TerminalTitleUsageValue.make(accountName: nil, snapshot: snapshot, share: nil)
        return value.hasAccountRings ? value : nil
    }

    /// "5-hour limit 42 percent used. Weekly limit 18 percent used." The
    /// row's accessibility value and the ring's tooltip. The row's own label
    /// names the account, so the text has no name. At 80 percent or more it
    /// ends with "Warning." (the shape and the words carry it, not colour).
    static func spokenValue(_ value: TerminalTitleUsageRingsValue) -> String {
        TerminalTitleRingsLayout.accessibilityValue(for: value)
    }
}

/// A leaf that reads the usage pipeline for one account and hands the ring
/// numbers to a row. Only this view's body reads the usage arrays, so a new
/// read redraws the row and not the whole pane.
struct AgentRowUsageReader<Content: View>: View {
    let kind: AgentProfileKind?
    /// `nil` for the default account.
    var profileID: UUID?
    @ViewBuilder let content: (TerminalTitleUsageRingsValue?) -> Content

    var body: some View {
        content(value)
    }

    private var value: TerminalTitleUsageRingsValue? {
        guard let kind else { return nil }
        let companion = NotchCompanionModel.shared
        return AgentRowUsage.value(
            snapshot: AgentRowUsage.snapshot(
                kind: kind, profileID: profileID,
                providerSnapshots: companion.usageSnapshots,
                accountSnapshots: companion.usageAccountSnapshots))
    }
}

/// The small account rings of one row, 16 pt. Hidden from accessibility:
/// the row says the percent in words as its value.
struct AgentRowUsageMark: View {
    @Environment(\.rafuTheme) private var theme
    @Environment(\.colorSchemeContrast) private var contrast
    let value: TerminalTitleUsageRingsValue

    var body: some View {
        TerminalTitleUsageRings(
            value: value, layout: .rings,
            ink: .settings(
                theme: theme, palette: NotchCompanionModel.shared.usageRingPalette,
                increasedContrast: contrast == .increased)
        )
        .help(AgentRowUsage.spokenValue(value))
        .accessibilityHidden(true)
    }
}
