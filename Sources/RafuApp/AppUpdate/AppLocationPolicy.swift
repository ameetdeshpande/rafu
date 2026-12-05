import Foundation

/// Where the running app bundle is, and whether Rafu offers to move itself
/// to `~/Applications`. Pure, so the rules are tested without a real bundle.
nonisolated enum AppLocationPolicy {
    /// The defaults key that records that the offer was shown one time.
    static let offerShownKey = "appUpdate.moveToApplicationsOffered"

    /// Why the bundle is in a place that Rafu offers to leave.
    enum Reason: Equatable, Sendable {
        case downloads
        case desktop
        /// macOS runs the app from a random read-only copy (App
        /// Translocation) because the app is in quarantine and was not moved.
        case translocated
    }

    /// The reason to offer the move, or nil when Rafu stays where it is.
    static func moveReason(bundlePath: String, homeDirectory: String) -> Reason? {
        if bundlePath.contains("/AppTranslocation/") { return .translocated }
        let bundle = standardized(bundlePath)
        let home = standardized(homeDirectory)
        if isInside(bundle, folder: home + "/Downloads") { return .downloads }
        if isInside(bundle, folder: home + "/Desktop") { return .desktop }
        return nil
    }

    /// True when the one-time offer must show now.
    static func shouldOfferMove(
        isLightning: Bool, bundlePath: String, homeDirectory: String, offerAlreadyShown: Bool
    ) -> Bool {
        guard !isLightning, !offerAlreadyShown else { return false }
        return moveReason(bundlePath: bundlePath, homeDirectory: homeDirectory) != nil
    }

    /// `~/Applications`.
    static func applicationsFolder(homeDirectory: URL) -> URL {
        homeDirectory.appending(path: "Applications", directoryHint: .isDirectory)
    }

    /// `~/Applications/<bundle name>`, with the same name as the source.
    static func destination(for bundleURL: URL, homeDirectory: URL) -> URL {
        applicationsFolder(homeDirectory: homeDirectory).appending(
            path: bundleURL.lastPathComponent, directoryHint: .isDirectory)
    }

    private static func standardized(_ path: String) -> String {
        var value = (path as NSString).standardizingPath
        while value.count > 1, value.hasSuffix("/") { value.removeLast() }
        return value
    }

    private static func isInside(_ path: String, folder: String) -> Bool {
        path.hasPrefix(folder + "/")
    }
}
