import Foundation

/// What changed in the app version since the last launch of this app copy.
///
/// Rafu and Rafu Lightning have their own defaults domain, so each copy keeps
/// its own last version. Features that act one time after an update (the
/// agent reconnect notice, the permissions check, the updater) read
/// `AppVersionChange.thisLaunch` and keep their own "handled" key; this type
/// only answers "is this the first launch of a new version?".
public enum AppVersionChange: Equatable, Sendable {
    /// No version was stored: the first launch of this copy, or the first
    /// launch of a build that has this type.
    case firstLaunch(current: String)
    /// The stored version equals the current one.
    case unchanged(current: String)
    /// The stored version differs from the current one. A downgrade is also
    /// a change.
    case changed(from: String, to: String)

    /// The defaults key that holds the version of the last launch.
    public static let lastLaunchedVersionKey = "app.lastLaunchedVersion"

    /// The pure compare.
    public static func evaluate(previous: String?, current: String) -> AppVersionChange {
        guard let previous, !previous.isEmpty else { return .firstLaunch(current: current) }
        return previous == current
            ? .unchanged(current: current) : .changed(from: previous, to: current)
    }

    /// Reads the stored version, stores `current`, and returns the change.
    /// Call it once for each launch; `thisLaunch` does that.
    public static func recordLaunch(
        current: String, defaults: UserDefaults
    ) -> AppVersionChange {
        let change = evaluate(
            previous: defaults.string(forKey: lastLaunchedVersionKey), current: current)
        defaults.set(current, forKey: lastLaunchedVersionKey)
        return change
    }

    /// The change for this process, computed once on first use (a `static
    /// let` initializes lazily and one time). The version is the one CI
    /// stamps into `RafuBuildInformation.version`.
    public static let thisLaunch: AppVersionChange = recordLaunch(
        current: RafuBuildInformation.version, defaults: .standard)

    /// The current version.
    public var current: String {
        switch self {
        case .firstLaunch(let current), .unchanged(let current): current
        case .changed(_, let to): to
        }
    }

    /// True on the first launch of a version that differs from the last one.
    public var isUpdate: Bool {
        if case .changed = self { return true }
        return false
    }
}
