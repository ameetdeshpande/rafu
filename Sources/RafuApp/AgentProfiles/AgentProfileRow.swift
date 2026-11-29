import AppKit
import RafuCore
import SwiftUI

/// What a row asks its host to do.
enum AgentProfileRowAction: Hashable {
    case check
    case signIn
    case signOut
    case rename
    case changeIcon
    case showInFinder
    case remove

    /// The More menu of a stored profile.
    static let profileMenu: [AgentProfileRowAction] = [
        .rename, .changeIcon, .showInFinder, .signIn, .signOut, .remove,
    ]
    /// The More menu of the Default row (not editable).
    static let defaultMenu: [AgentProfileRowAction] = [.showInFinder, .signIn, .signOut]

    var menuTitle: String {
        switch self {
        case .check: "Check"
        case .signIn: "Sign In…"
        case .signOut: "Sign Out…"
        case .rename: "Rename…"
        case .changeIcon: "Change Icon…"
        case .showInFinder: "Show Folder in Finder"
        case .remove: "Remove…"
        }
    }
}

/// One profile row: icon, name, folder, status chip (glyph and word), kind
/// word, optional email, a primary action (Sign In… when signed out or
/// expired, else Check) and an optional More menu.
///
/// Standalone: plain values and one action closure, no Settings model and no
/// `Form` layout, so the Navigator sidebar and a Start Agent popover can use
/// it too. The text part is one accessibility element.
struct AgentProfileRow: View {
    let name: String
    let kind: AgentProfileKind
    let icon: AgentProfileIcon
    /// The full folder path (the CLI's own folder for Default).
    let folderPath: String
    let state: AgentProfileCheckState
    /// Shown only when not `nil`; the host decides by the email switch.
    var email: String?
    var expectedSignIn: AgentProfileSignInKind?
    var home: String = NSHomeDirectory()
    var showsPrimaryAction = true
    /// Empty: no More menu.
    var moreActions: [AgentProfileRowAction] = []
    let perform: (AgentProfileRowAction) -> Void

    var body: some View {
        HStack(alignment: .center, spacing: RafuMetrics.space3) {
            AgentProfileRowSummary(
                name: name, kind: kind, icon: icon, folderPath: folderPath, state: state,
                email: email, expectedSignIn: expectedSignIn, home: home)
            Spacer(minLength: RafuMetrics.space2)
            if showsPrimaryAction { primaryButton }
            if !moreActions.isEmpty { moreMenu }
        }
        .padding(.vertical, 2)
    }

    /// The primary action for a state: Sign In… when signed out or expired.
    static func primaryAction(for state: AgentProfileCheckState) -> AgentProfileRowAction {
        guard let status = state.status else { return .check }
        return status.state == .signedOut || status.state == .expired ? .signIn : .check
    }

    @ViewBuilder
    private var primaryButton: some View {
        switch Self.primaryAction(for: state) {
        case .signIn:
            Button("Sign In…") { perform(.signIn) }
                .help("Sign in to \(name) in a visible terminal.")
        default:
            Button("Check") { perform(.check) }
                .disabled(state == .checking)
                .help("Ask \(kind.displayName) for the status of \(name).")
        }
    }

    private var moreMenu: some View {
        Menu {
            ForEach(moreActions, id: \.self) { action in
                if action == .remove {
                    Divider()
                    Button(action.menuTitle, role: .destructive) { perform(action) }
                } else {
                    Button(action.menuTitle) { perform(action) }
                }
            }
        } label: {
            Label("More", systemImage: "ellipsis.circle")
                .labelStyle(.iconOnly)
        }
        .menuIndicator(.hidden)
        .fixedSize()
        .help("More actions for \(name)")
        .accessibilityLabel("More actions for \(name)")
    }
}

/// The text part of a row: one accessibility element.
private struct AgentProfileRowSummary: View {
    @Environment(\.rafuTheme) private var theme
    let name: String
    let kind: AgentProfileKind
    let icon: AgentProfileIcon
    let folderPath: String
    let state: AgentProfileCheckState
    let email: String?
    let expectedSignIn: AgentProfileSignInKind?
    let home: String

    var body: some View {
        HStack(alignment: .top, spacing: RafuMetrics.space2) {
            AgentProfileIconView(icon, size: 22)
                .padding(.top, 1)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: RafuMetrics.space2) {
                    Text(name).fontWeight(.semibold)
                    AgentProfileStatusChip(state: state)
                    if let kindWord = state.status?.kindWord {
                        Text(kindWord)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                Text(displayFolder)
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(folderPath)
                if let email {
                    Text(email)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                if let help {
                    Text(help)
                        .font(.caption)
                        .foregroundStyle(theme.palette.textMuted)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(
            AgentProfileStatusPresentation.accessibilityLabel(
                name: name, kind: kind, state: state, email: email, folder: displayFolder)
        )
        .accessibilityValue(folderPath)
    }

    private var displayFolder: String {
        AgentProfileSignIn.abbreviated(folderPath, home: home)
    }

    private var help: String? {
        AgentProfileStatusPresentation.help(
            state, kind: kind, folder: folderPath, home: home, expectedSignIn: expectedSignIn,
            now: Date())
    }
}

/// The header of one agent's group: the vendor mark, the agent name, the
/// number of profiles, and an optional Add button. Standalone, like
/// `AgentProfileRow`.
struct AgentProfileAgentHeader: View {
    let kind: AgentProfileKind
    /// `nil` hides the count.
    var profileCount: Int?
    /// `false` adds "Not installed".
    var isInstalled = true
    /// `nil` hides the Add button.
    var onAdd: (() -> Void)?

    var body: some View {
        HStack(spacing: RafuMetrics.space2) {
            HStack(spacing: RafuMetrics.space2) {
                AgentIconView(cli: kind.cli, size: 14)
                Text(kind.displayName).font(.subheadline.weight(.semibold))
                if let detail {
                    Text(detail)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(
                ([kind.displayName] + [detail].compactMap { $0 }).joined(separator: ", ")
            )
            .accessibilityAddTraits(.isHeader)
            Spacer()
            if let onAdd {
                Button("Add Profile…", action: onAdd)
                    .controlSize(.small)
                    .help("Add an account profile for \(kind.displayName).")
                    .accessibilityLabel("Add \(kind.displayName) profile")
            }
        }
    }

    private var detail: String? {
        if !isInstalled { return "Not installed" }
        guard let profileCount else { return nil }
        return profileCount == 1 ? "1 profile" : "\(profileCount) profiles"
    }
}
