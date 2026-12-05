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

    /// `/Applications/<bundle name>`: the system-wide folder. Rafu never
    /// writes there, but an old copy there stays in the Dock and in Spotlight.
    static func systemApplicationsCopy(for bundleURL: URL) -> URL {
        URL(filePath: "/Applications", directoryHint: .isDirectory).appending(
            path: bundleURL.lastPathComponent, directoryHint: .isDirectory)
    }

    /// The text of the "Move Rafu" offer. The sentence about updates shows
    /// only when the updater can run in this copy. The sentence about an old
    /// copy shows only when one is in `/Applications`.
    static func offerMessage(
        sourceFolder: String, updaterAvailable: Bool, copyInApplications: Bool
    ) -> String {
        var sentences = ["Rafu runs from “\(sourceFolder)”."]
        if updaterAvailable {
            sentences.append("In ~/Applications, updates can replace it.")
        }
        if copyInApplications {
            sentences.append(
                "A copy of Rafu is in /Applications. The Dock can open that old copy. Rafu does not delete it."
            )
        }
        sentences.append("After the move, Rafu restarts. All terminals and agents in Rafu stop.")
        return sentences.joined(separator: " ")
    }

    /// The text when the move worked but the quit did not happen.
    static func movedButStillOpenMessage(destinationPath: String) -> String {
        "Rafu moved to \(destinationPath). Quit Rafu and open it again from there."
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
