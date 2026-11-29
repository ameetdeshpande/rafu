import Foundation
import Synchronization

/// "Show usage rings in terminal title bars". On by default. This type only
/// holds the key and the read rule; the Settings control and the header that
/// reads it come in a later package.
nonisolated enum TerminalTitleRingsPreference {
    static let key = "usage.terminalTitleRings"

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
}
