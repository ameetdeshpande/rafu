import Foundation

/// Whether this copy of Rafu may start its updater, and why not.
public enum AppUpdateAvailability: Equatable, Sendable {
    /// The updater may start.
    case available
    /// Rafu Lightning is a local development copy; it never updates itself.
    case lightning
    /// A build whose version ends in `-dev` never updates itself.
    case developmentBuild
    /// The Info.plist has no feed URL or no public signing key.
    case notConfigured

    public var isAvailable: Bool { self == .available }
}

/// The pure rules of the app updater: who may update, and which appcast
/// channels a build reads. The Sparkle boundary in the app applies them.
public enum AppUpdatePolicy {
    /// The Info.plist key of the appcast URL (Sparkle's name).
    public static let feedURLKey = "SUFeedURL"
    /// The Info.plist key of the EdDSA public key (Sparkle's name).
    public static let publicKeyKey = "SUPublicEDKey"
    /// The appcast channel of pre-release builds
    /// (`<sparkle:channel>beta</sparkle:channel>`).
    public static let betaChannel = "beta"
    /// One automatic check each day.
    public static let checkInterval: TimeInterval = 86_400

    /// The guards, in order: Rafu Lightning, then a `-dev` version, then a
    /// missing feed URL or public key.
    public static func availability(
        isLightning: Bool, version: String, feedURL: String?, publicKey: String?
    ) -> AppUpdateAvailability {
        if isLightning { return .lightning }
        if version.hasSuffix("-dev") { return .developmentBuild }
        guard let feedURL = trimmed(feedURL), let url = URL(string: feedURL),
            url.scheme?.lowercased() == "https", trimmed(publicKey) != nil
        else { return .notConfigured }
        return .available
    }

    /// The availability for this process, from the Info.plist of `bundle`.
    public static func availability(
        identity: RafuAppIdentity, version: String, bundle: Bundle
    ) -> AppUpdateAvailability {
        availability(
            isLightning: identity.isLightning, version: version,
            feedURL: bundle.object(forInfoDictionaryKey: feedURLKey) as? String,
            publicKey: bundle.object(forInfoDictionaryKey: publicKeyKey) as? String)
    }

    /// A pre-release build (`0.1.30-beta`) also reads the beta channel. A
    /// release build reads only the default channel (an empty set). A
    /// version that does not parse is treated as a release.
    public static func allowedChannels(for version: String) -> Set<String> {
        guard let parsed = SemanticVersion(version), parsed.isPrerelease else { return [] }
        return [betaChannel]
    }

    private static func trimmed(_ value: String?) -> String? {
        guard let value = value?.trimmingCharacters(in: .whitespacesAndNewlines), !value.isEmpty
        else { return nil }
        return value
    }
}
