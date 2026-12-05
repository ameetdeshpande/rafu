import Foundation
import Testing

@testable import RafuApp

struct AppLocationPolicyTests {
    private let home = "/Users/someone"

    @Test func downloadsAndDesktopAreOffered() {
        #expect(
            AppLocationPolicy.moveReason(
                bundlePath: "/Users/someone/Downloads/Rafu.app", homeDirectory: home) == .downloads)
        #expect(
            AppLocationPolicy.moveReason(
                bundlePath: "/Users/someone/Downloads/Rafu-v0.1.31/Rafu.app/",
                homeDirectory: home + "/") == .downloads)
        #expect(
            AppLocationPolicy.moveReason(
                bundlePath: "/Users/someone/Desktop/Rafu.app", homeDirectory: home) == .desktop)
    }

    @Test func anAppTranslocationPathIsOffered() {
        #expect(
            AppLocationPolicy.moveReason(
                bundlePath:
                    "/private/var/folders/xy/abc/T/AppTranslocation/1234-5678/d/Rafu.app",
                homeDirectory: home) == .translocated)
    }

    @Test(arguments: [
        "/Applications/Rafu.app", "/Users/someone/Applications/Rafu.app",
        "/Users/someone/DownloadsArchive/Rafu.app", "/Users/someone/Downloads",
        "/Users/other/Downloads/Rafu.app", "/Volumes/Rafu/Rafu.app",
    ])
    func otherPlacesAreNotOffered(_ path: String) {
        #expect(AppLocationPolicy.moveReason(bundlePath: path, homeDirectory: home) == nil)
    }

    @Test func theOfferShowsOneTimeAndNeverInRafuLightning() {
        let path = "/Users/someone/Downloads/Rafu.app"
        #expect(
            AppLocationPolicy.shouldOfferMove(
                isLightning: false, bundlePath: path, homeDirectory: home, offerAlreadyShown: false)
        )
        #expect(
            !AppLocationPolicy.shouldOfferMove(
                isLightning: false, bundlePath: path, homeDirectory: home, offerAlreadyShown: true))
        #expect(
            !AppLocationPolicy.shouldOfferMove(
                isLightning: true, bundlePath: path, homeDirectory: home, offerAlreadyShown: false))
    }

    @Test func theDestinationIsTheUserApplicationsFolder() {
        let destination = AppLocationPolicy.destination(
            for: URL(filePath: "/Users/someone/Downloads/Rafu.app"),
            homeDirectory: URL(filePath: home, directoryHint: .isDirectory))
        #expect(destination.path(percentEncoded: false) == "/Users/someone/Applications/Rafu.app/")
    }
}
