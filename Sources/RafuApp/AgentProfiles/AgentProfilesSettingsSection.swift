import AppKit
import RafuCore
import SwiftUI

/// The sheets of the Agent profiles section. One `.sheet(item:)` shows them.
enum AgentProfilesSheet: Identifiable {
    case create(AgentProfileCreatePrefill)
    case signIn(AgentProfileSignInRequest)
    case remove(AgentProfile)
    case rename(AgentProfile)
    case icon(AgentProfile)

    var id: String {
        switch self {
        case .create: "create"
        case .signIn(let request): "sign-in-\(request.id.uuidString)"
        case .remove(let profile): "remove-\(profile.id.uuidString)"
        case .rename(let profile): "rename-\(profile.id.uuidString)"
        case .icon(let profile): "icon-\(profile.id.uuidString)"
        }
    }
}

/// Settings ▸ Agents ▸ Agent profiles: the home of profile create, sign-in,
/// check, rename and remove. Rafu keeps no secret here and has no field for a
/// key.
struct AgentProfilesSettingsSection: View {
    @AppStorage(AgentProfileEmailPreference.key) private var showsEmail = false
    @State private var sheet: AgentProfilesSheet?
    /// The sheet to show when the current one has closed.
    @State private var nextSheet: AgentProfilesSheet?
    /// A remove that waits for its sign-out sheet to close.
    @State private var pendingRemoval: (id: UUID, moveToTrash: Bool)?
    @State private var trashFailed = false
    private let model = AgentProfilesModel.shared

    var body: some View {
        Group {
            AgentProfilesListSection(
                model: model, showsEmail: showsEmail, trashFailed: $trashFailed,
                addProfile: { openCreate() }, perform: perform)
            AgentProfilesFoundSection(model: model) { prefill in openCreate(prefill) }
            AgentProfilesLauncherSection(model: model) { prefill in openCreate(prefill) }
            Section {
                Toggle("Show the account email of each profile", isOn: $showsEmail)
            } header: {
                Text("Options")
            } footer: {
                Text(
                    "Rafu reads the email from the agent at each check. It is kept in memory only. Agents on the board never see it."
                )
            }
            AgentProfilesScopeSection()
        }
        .task {
            model.checkStale()
            await model.scanFoundFolders()
            await model.refreshInstalled()
        }
        .onChange(of: model.pendingCreateRequest, initial: true) { _, requested in
            guard requested else { return }
            model.pendingCreateRequest = false
            openCreate()
        }
        .sheet(item: $sheet, onDismiss: showNextSheet) { sheet in
            sheetContent(sheet)
        }
    }

    @ViewBuilder
    private func sheetContent(_ sheet: AgentProfilesSheet) -> some View {
        switch sheet {
        case .create(let prefill):
            AgentProfileCreateSheet(model: model, prefill: prefill) { profile, signInNow in
                guard signInNow else {
                    model.check(AgentProfilesModel.Row(target: .profile(profile)))
                    return
                }
                nextSheet = .signIn(
                    AgentProfileSignInRequest(
                        row: AgentProfilesModel.Row(target: .profile(profile)),
                        action: .signIn(profile.expectedSignIn)))
            }
        case .signIn(let request):
            AgentProfileSignInSheet(model: model, request: request) { _ in
                finishPendingRemoval(after: request)
            }
        case .remove(let profile):
            AgentProfileRemoveSheet(profile: profile, home: model.home) { options in
                remove(profile, options: options)
            }
        case .rename(let profile):
            AgentProfileRenameSheet(model: model, profile: profile)
        case .icon(let profile):
            AgentProfileIconSheet(model: model, profile: profile)
        }
    }

    // MARK: Actions

    private func openCreate(_ prefill: AgentProfileCreatePrefill = AgentProfileCreatePrefill()) {
        present(.create(prefill))
    }

    private func present(_ next: AgentProfilesSheet) {
        if sheet == nil {
            sheet = next
        } else {
            nextSheet = next
        }
    }

    private func showNextSheet() {
        guard let next = nextSheet else { return }
        nextSheet = nil
        sheet = next
    }

    private func perform(_ action: AgentProfileRowAction, on row: AgentProfilesModel.Row) {
        switch action {
        case .check:
            model.check(row)
        case .signIn:
            let signIn = row.profile?.expectedSignIn
            present(.signIn(AgentProfileSignInRequest(row: row, action: .signIn(signIn))))
        case .signOut:
            present(.signIn(AgentProfileSignInRequest(row: row, action: .signOut)))
        case .rename:
            if let profile = row.profile { present(.rename(profile)) }
        case .changeIcon:
            if let profile = row.profile { present(.icon(profile)) }
        case .showInFinder:
            let path = row.folder ?? (model.home + "/" + row.kind.defaultFolderName)
            NSWorkspace.shared.activateFileViewerSelecting([
                URL(fileURLWithPath: path, isDirectory: true)
            ])
        case .remove:
            if let profile = row.profile { present(.remove(profile)) }
        }
    }

    private func remove(_ profile: AgentProfile, options: AgentProfileRemoveOptions) {
        let moveToTrash = options.moveToTrash && AgentProfileRemoveSheet.offersTrash(for: profile)
        guard options.signOutFirst else {
            Task {
                if await !model.remove(profile.id, moveToTrash: moveToTrash) { trashFailed = true }
            }
            return
        }
        pendingRemoval = (profile.id, moveToTrash)
        nextSheet = .signIn(
            AgentProfileSignInRequest(
                row: AgentProfilesModel.Row(target: .profile(profile)), action: .signOut))
    }

    private func finishPendingRemoval(after request: AgentProfileSignInRequest) {
        guard let pending = pendingRemoval, request.action == .signOut,
            request.row.profile?.id == pending.id
        else { return }
        pendingRemoval = nil
        Task {
            if await !model.remove(pending.id, moveToTrash: pending.moveToTrash) {
                trashFailed = true
            }
        }
    }
}

/// The list: for each agent a Default row and the profiles.
private struct AgentProfilesListSection: View {
    let model: AgentProfilesModel
    let showsEmail: Bool
    @Binding var trashFailed: Bool
    let addProfile: () -> Void
    let perform: (AgentProfileRowAction, AgentProfilesModel.Row) -> Void

    var body: some View {
        Section {
            if trashFailed {
                HStack(alignment: .top) {
                    Label(
                        "Rafu could not move the folder to the Trash. The profile is removed. The folder is still on this Mac.",
                        systemImage: "exclamationmark.triangle"
                    )
                    .fixedSize(horizontal: false, vertical: true)
                    Spacer()
                    Button("Dismiss") { trashFailed = false }
                }
            }
            ForEach(AgentProfileKind.allCases, id: \.self) { kind in
                AgentProfileAgentHeader(
                    kind: kind, profileCount: model.store.profiles(of: kind).count,
                    isInstalled: model.installed[kind] != false)
                ForEach(model.rows(of: kind)) { row in
                    let state = model.state(of: row)
                    AgentProfileRow(
                        name: row.name, kind: row.kind, icon: row.icon,
                        folderPath: row.folder ?? (model.home + "/" + row.kind.defaultFolderName),
                        state: state, email: showsEmail ? state.status?.email : nil,
                        expectedSignIn: row.profile?.expectedSignIn, home: model.home,
                        moreActions: row.profile == nil
                            ? AgentProfileRowAction.defaultMenu : AgentProfileRowAction.profileMenu,
                        perform: { perform($0, row) })
                }
            }
            if model.store.profiles.isEmpty {
                VStack(spacing: RafuMetrics.space2) {
                    Text("No profiles. Rafu uses your default account for each agent.")
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                    Button("Add Profile…", action: addProfile)
                }
                .frame(maxWidth: .infinity, alignment: .center)
                .padding(.vertical, RafuMetrics.space2)
            }
        } header: {
            HStack {
                Text("Agent profiles")
                Spacer()
                Button("Check All") { model.checkAll() }
                    .controlSize(.small)
                    .help("Ask each agent for the status of each profile.")
                Button("Add Profile…", action: addProfile)
                    .controlSize(.small)
                    .help("Add an account profile for Claude Code or Codex.")
            }
        } footer: {
            Text(
                "A check runs the agent's status command with a small set of variables. A node with \"Remove API key and gateway variables\" off can give another result, because the shell's variables reach that agent."
            )
        }
    }
}

/// Folders next to the default ones, found by name only.
private struct AgentProfilesFoundSection: View {
    let model: AgentProfilesModel
    let add: (AgentProfileCreatePrefill) -> Void

    var body: some View {
        Section {
            if model.foundFolders.isEmpty {
                Text("No other agent folders found.")
                    .foregroundStyle(.secondary)
            }
            ForEach(model.foundFolders, id: \.folderName) { candidate in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("~/\(candidate.folderName)").font(.callout.monospaced())
                        Text(candidate.kind.displayName)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .accessibilityElement(children: .combine)
                    Spacer()
                    Button("Add") {
                        add(
                            AgentProfileCreatePrefill(
                                kind: candidate.kind, name: candidate.suggestedName,
                                existingFolder: model.home + "/" + candidate.folderName))
                    }
                    .accessibilityLabel("Add ~/\(candidate.folderName)")
                }
            }
        } header: {
            Text("Found on this Mac")
        } footer: {
            Text("Rafu reads folder names only. It opens no file.")
        }
    }
}

/// Launcher scripts in `~/.local/bin`, read only when the user asks.
private struct AgentProfilesLauncherSection: View {
    let model: AgentProfilesModel
    let add: (AgentProfileCreatePrefill) -> Void

    var body: some View {
        Section {
            HStack {
                Button("Look for Launcher Scripts") {
                    Task { await model.scanLaunchers() }
                }
                .disabled(model.launcherScanState == .scanning)
                if model.launcherScanState == .scanning {
                    ProgressView().controlSize(.small)
                }
            }
            if model.launcherScanState == .scanned, model.launchers.isEmpty {
                Text("No launcher scripts found.")
                    .foregroundStyle(.secondary)
            }
            ForEach(model.launchers) { launcher in
                AgentProfileLauncherRow(
                    launcher: launcher, home: model.home, isAdded: model.isAdded(launcher)
                ) {
                    guard let folder = launcher.folder else { return }
                    add(
                        AgentProfileCreatePrefill(
                            kind: launcher.kind, name: launcher.suggestedName,
                            existingFolder: folder))
                }
            }
        } header: {
            Text("Launcher scripts")
        } footer: {
            Text(
                "Rafu reads at most 4 KiB of each claude- or codex- file in ~/.local/bin to find the folder. It keeps and shows nothing else from the file, and changes no file."
            )
        }
    }
}

private struct AgentProfileLauncherRow: View {
    let launcher: AgentProfilesModel.FoundLauncher
    let home: String
    let isAdded: Bool
    let add: () -> Void

    var body: some View {
        HStack(alignment: .top) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.callout.monospaced())
                ForEach(notes, id: \.self) { note in
                    Text(note)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .accessibilityElement(children: .combine)
            Spacer()
            if isAdded {
                Text("Added").foregroundStyle(.secondary)
            } else {
                Button("Add", action: add)
                    .disabled(launcher.folder == nil)
                    .accessibilityLabel("Add \(launcher.fileName)")
            }
        }
    }

    private var title: String {
        guard let folder = launcher.folder else { return launcher.fileName }
        return "\(launcher.fileName) → \(AgentProfileSignIn.abbreviated(folder, home: home))"
    }

    private var notes: [String] {
        var result: [String] = []
        switch launcher.scan.folder {
        case .notUnderstood, .absent:
            result.append(
                "Rafu could not read the folder from this script. Add the profile by hand.")
        case .found:
            break
        }
        for name in launcher.extraUnsetNames {
            result.append("This script also removes \(name). Rafu does not remove it.")
        }
        if launcher.scan.execsByPath {
            let agent = launcher.kind.displayName
            result.append(
                "This script starts \(agent) by a full path. In an Ensemble terminal it starts with no Rafu tools. Use the node's profile menu there."
            )
        }
        return result
    }
}

/// What a profile changes today, and what it does not change yet.
private struct AgentProfilesScopeSection: View {
    var body: some View {
        Section("What a profile changes today") {
            Text(
                "Changes: the account of Claude Code and Codex in Ensemble terminal nodes, and Rafu's tools in those agents."
            )
            .fixedSize(horizontal: false, vertical: true)
            Text(
                "Does not change yet: activity tracking and Up next for that profile, Agent History, Usage, skills installed by Rafu, the Agent Terminal sheet, Meetings. These use your default account."
            )
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
        }
    }
}
