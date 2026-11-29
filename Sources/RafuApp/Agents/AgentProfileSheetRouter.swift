import AppKit
import Observation
import RafuCore
import SwiftUI

/// The sheets of agent profiles. One `.sheet(item:)` shows them.
enum AgentProfilesSheet: Identifiable, Equatable {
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

    static func == (lhs: AgentProfilesSheet, rhs: AgentProfilesSheet) -> Bool {
        lhs.id == rhs.id
    }
}

/// The routing of the profile sheets for one window: which sheet shows,
/// which one waits until the current one closes, and a remove that waits
/// for its sign-out sheet. Made from the Settings section so the Agents
/// pane shows the same sheets; it holds no profile data of its own.
@Observable
@MainActor
final class AgentProfileSheetRouter {
    var sheet: AgentProfilesSheet?
    /// The sheet to show when the current one has closed.
    private(set) var nextSheet: AgentProfilesSheet?
    /// A remove that waits for its sign-out sheet to close.
    private(set) var pendingRemoval: (id: UUID, moveToTrash: Bool)?
    /// The folder could not go to the Trash; the profile is removed.
    var trashFailed = false

    @ObservationIgnored let model: AgentProfilesModel
    @ObservationIgnored private let revealInFinder: @MainActor (String) -> Void

    init(
        model: AgentProfilesModel = .shared,
        revealInFinder: @escaping @MainActor (String) -> Void = { path in
            NSWorkspace.shared.activateFileViewerSelecting([
                URL(fileURLWithPath: path, isDirectory: true)
            ])
        }
    ) {
        self.model = model
        self.revealInFinder = revealInFinder
    }

    func openCreate(_ prefill: AgentProfileCreatePrefill = AgentProfileCreatePrefill()) {
        present(.create(prefill))
    }

    /// Shows `next` now, or after the sheet that shows now has closed.
    func present(_ next: AgentProfilesSheet) {
        if sheet == nil {
            sheet = next
        } else {
            nextSheet = next
        }
    }

    /// The `onDismiss` of the sheet: shows the sheet that waits, if any.
    func showNextSheet() {
        guard let next = nextSheet else { return }
        nextSheet = nil
        sheet = next
    }

    /// The folder of a row, the agent's own folder for Default.
    func folder(of row: AgentProfilesModel.Row) -> String {
        row.folder ?? (model.home + "/" + row.kind.defaultFolderName)
    }

    func perform(_ action: AgentProfileRowAction, on row: AgentProfilesModel.Row) {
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
            revealInFinder(folder(of: row))
        case .remove:
            if let profile = row.profile { present(.remove(profile)) }
        }
    }

    /// After the create sheet: check the new profile, or sign in now.
    func created(_ profile: AgentProfile, signInNow: Bool) {
        let row = AgentProfilesModel.Row(target: .profile(profile))
        guard signInNow else {
            model.check(row)
            return
        }
        nextSheet = .signIn(
            AgentProfileSignInRequest(row: row, action: .signIn(profile.expectedSignIn)))
    }

    func remove(_ profile: AgentProfile, options: AgentProfileRemoveOptions) {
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

    /// After a sign-in sheet: finishes a remove that waited for its sign-out.
    func finishPendingRemoval(after request: AgentProfileSignInRequest) {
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

extension View {
    /// The one sheet host of the profile sheets for a window.
    func agentProfileSheets(_ router: AgentProfileSheetRouter) -> some View {
        modifier(AgentProfileSheetsModifier(router: router))
    }
}

private struct AgentProfileSheetsModifier: ViewModifier {
    @Bindable var router: AgentProfileSheetRouter

    func body(content: Content) -> some View {
        content
            .sheet(item: $router.sheet, onDismiss: router.showNextSheet) { sheet in
                sheetContent(sheet)
            }
    }

    @ViewBuilder
    private func sheetContent(_ sheet: AgentProfilesSheet) -> some View {
        let model = router.model
        switch sheet {
        case .create(let prefill):
            AgentProfileCreateSheet(model: model, prefill: prefill) { profile, signInNow in
                router.created(profile, signInNow: signInNow)
            }
        case .signIn(let request):
            AgentProfileSignInSheet(model: model, request: request) { _ in
                router.finishPendingRemoval(after: request)
            }
        case .remove(let profile):
            AgentProfileRemoveSheet(profile: profile, home: model.home) { options in
                router.remove(profile, options: options)
            }
        case .rename(let profile):
            AgentProfileRenameSheet(model: model, profile: profile)
        case .icon(let profile):
            AgentProfileIconSheet(model: model, profile: profile)
        }
    }
}
