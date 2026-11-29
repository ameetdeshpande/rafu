import Foundation
import RafuCore
import Testing

@testable import RafuApp

/// The profile sheet routing that moved from Settings into the Agents pane.
@Suite("Agent profile sheet router")
@MainActor
struct AgentProfileSheetRouterTests {
    @MainActor
    private final class Revealed {
        var paths: [String] = []
    }

    private static func profile(_ name: String = "Work") throws -> AgentProfile {
        AgentProfile(
            kind: .claude, name: name, configDirectory: "/Users/me/.claude-work",
            expectedSignIn: .subscription)
    }

    private func router(_ revealed: Revealed) -> AgentProfileSheetRouter {
        AgentProfileSheetRouter(revealInFinder: { revealed.paths.append($0) })
    }

    @Test("A second sheet waits until the first one closes")
    func queue() throws {
        let router = router(Revealed())
        let profile = try Self.profile()
        router.openCreate()
        #expect(router.sheet?.id == "create")
        router.present(.rename(profile))
        #expect(router.sheet?.id == "create")
        router.sheet = nil
        router.showNextSheet()
        #expect(router.sheet == .rename(profile))
        router.sheet = nil
        router.showNextSheet()
        #expect(router.sheet == nil)
    }

    @Test("Row actions open the matching sheet or reveal the folder")
    func actions() throws {
        let revealed = Revealed()
        let router = router(revealed)
        let profile = try Self.profile()
        let row = AgentProfilesModel.Row(target: .profile(profile))
        router.perform(.rename, on: row)
        #expect(router.sheet == .rename(profile))
        router.sheet = nil
        router.perform(.changeIcon, on: row)
        #expect(router.sheet == .icon(profile))
        router.sheet = nil
        router.perform(.remove, on: row)
        #expect(router.sheet == .remove(profile))
        router.sheet = nil
        router.perform(.signIn, on: row)
        guard case .signIn(let request) = router.sheet else {
            Issue.record("Sign In… did not open the sign-in sheet")
            return
        }
        #expect(request.row == row)
        router.sheet = nil
        router.perform(.showInFinder, on: row)
        #expect(revealed.paths == ["/Users/me/.claude-work"])
    }

    @Test("The Default row has no rename, icon or remove sheet")
    func defaultRow() {
        let router = router(Revealed())
        let row = AgentProfilesModel.Row(target: .default(.codex))
        for action in [AgentProfileRowAction.rename, .changeIcon, .remove] {
            router.perform(action, on: row)
            #expect(router.sheet == nil)
        }
        #expect(router.folder(of: row).hasSuffix("/" + AgentProfileKind.codex.defaultFolderName))
    }

    @Test("Create and Sign In queues the sign-in sheet for the new profile")
    func createThenSignIn() throws {
        let router = router(Revealed())
        let profile = try Self.profile()
        router.openCreate()
        router.created(profile, signInNow: true)
        router.sheet = nil
        router.showNextSheet()
        guard case .signIn(let request) = router.sheet else {
            Issue.record("No sign-in sheet after Create and Sign In")
            return
        }
        #expect(request.row.profile?.id == profile.id)
    }
}
