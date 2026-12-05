import Foundation
import Testing

@testable import RafuCore

struct AppVersionChangeTests {
    private func freshDefaults() throws -> UserDefaults {
        let name = "rafu.test.version.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defaults.removePersistentDomain(forName: name)
        return defaults
    }

    @Test func noStoredVersionIsAFirstLaunch() {
        #expect(
            AppVersionChange.evaluate(previous: nil, current: "0.1.30-beta")
                == .firstLaunch(current: "0.1.30-beta"))
        #expect(AppVersionChange.evaluate(previous: "", current: "1") == .firstLaunch(current: "1"))
    }

    @Test func theSameVersionIsUnchanged() {
        let change = AppVersionChange.evaluate(previous: "0.1.30-beta", current: "0.1.30-beta")
        #expect(change == .unchanged(current: "0.1.30-beta"))
        #expect(!change.isUpdate)
    }

    @Test func anotherVersionIsAnUpdateAlsoWhenItIsOlder() {
        let up = AppVersionChange.evaluate(previous: "0.1.30-beta", current: "0.1.31-beta")
        #expect(up == .changed(from: "0.1.30-beta", to: "0.1.31-beta"))
        #expect(up.isUpdate)
        #expect(up.current == "0.1.31-beta")
        #expect(AppVersionChange.evaluate(previous: "0.2.0", current: "0.1.0").isUpdate)
    }

    @Test func recordLaunchStoresTheVersionSoTheNextLaunchIsUnchanged() throws {
        let defaults = try freshDefaults()
        #expect(
            AppVersionChange.recordLaunch(current: "1.0.0", defaults: defaults)
                == .firstLaunch(current: "1.0.0"))
        #expect(
            AppVersionChange.recordLaunch(current: "1.0.0", defaults: defaults)
                == .unchanged(current: "1.0.0"))
        #expect(
            AppVersionChange.recordLaunch(current: "1.1.0", defaults: defaults)
                == .changed(from: "1.0.0", to: "1.1.0"))
        #expect(defaults.string(forKey: AppVersionChange.lastLaunchedVersionKey) == "1.1.0")
    }
}
