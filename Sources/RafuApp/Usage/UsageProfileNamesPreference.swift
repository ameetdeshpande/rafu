import Foundation
import Synchronization

/// Settings ▸ Usage ▸ Display: "Show profile names in the notch, the menu
/// bar and widgets". On by default. Off, each profile account shows as
/// "Claude 1", "Codex 2" with no icon outside Rafu's own windows, so a work
/// account does not show its name on a shared screen or a desktop widget.
/// Settings and the Ensemble always show the name.
nonisolated enum UsageProfileNamesPreference {
    static let key = "usage.showProfileNames"

    /// A switch a test can flip, without user defaults.
    final class TestSwitch: Sendable {
        private let value: Mutex<Bool>
        init(_ isOn: Bool) { value = Mutex(isOn) }
        var isOn: Bool {
            get { value.withLock { $0 } }
            set { value.withLock { $0 = newValue } }
        }
    }

    /// Tests set this for one task tree instead of writing user defaults.
    @TaskLocal static var override: TestSwitch?

    static func isOn(_ defaults: UserDefaults = .standard) -> Bool {
        override?.isOn ?? (defaults.object(forKey: key) as? Bool ?? true)
    }

    static func set(_ isOn: Bool, _ defaults: UserDefaults = .standard) {
        if let override {
            override.isOn = isOn
            return
        }
        defaults.set(isOn, forKey: key)
    }
}
