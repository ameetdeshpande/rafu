import Foundation
import RafuCore
import Testing

@testable import RafuApp

@MainActor
private final class FakeAppUpdater: AppUpdater {
    var startedChannels: [Set<String>] = []
    var checks = 0
    var startError: (any Error)?
    var automaticallyChecksForUpdates = true
    var onCanCheckForUpdatesChange: ((Bool) -> Void)?

    func start(allowedChannels: Set<String>) throws {
        if let startError { throw startError }
        startedChannels.append(allowedChannels)
    }

    func checkForUpdates() {
        checks += 1
    }
}

private struct StartFailure: Error {}

@MainActor
struct AppUpdateStoreTests {
    private func store(
        _ updater: FakeAppUpdater, _ availability: AppUpdateAvailability, version: String = "0.1.31"
    ) -> AppUpdateStore {
        AppUpdateStore(updater: updater, availability: { availability }, version: version)
    }

    @Test(arguments: [
        AppUpdateAvailability.lightning, .developmentBuild, .notConfigured,
    ])
    func aGuardedCopyNeverStartsTheEngine(_ availability: AppUpdateAvailability) {
        let updater = FakeAppUpdater()
        let store = store(updater, availability)
        store.start()
        store.checkForUpdates()
        #expect(updater.startedChannels.isEmpty)
        #expect(updater.checks == 0)
        #expect(!store.isRunning)
        #expect(!store.canCheckForUpdates)
        #expect(store.unavailableExplanation != nil)
    }

    @Test func aBuildWithNoFeedSaysUpdatesAreNotSetUp() {
        let store = store(FakeAppUpdater(), .notConfigured)
        store.start()
        #expect(store.unavailableExplanation == "Updates are not set up in this build.")
    }

    @Test func aReleaseBuildStartsOnceWithNoExtraChannel() {
        let updater = FakeAppUpdater()
        let store = store(updater, .available, version: "0.1.31")
        store.start()
        store.start()
        #expect(updater.startedChannels == [[]])
        #expect(store.isRunning)
        #expect(store.canCheckForUpdates)
        #expect(store.unavailableExplanation == nil)
    }

    @Test func aBetaBuildAlsoReadsTheBetaChannel() {
        let updater = FakeAppUpdater()
        store(updater, .available, version: "0.1.31-beta").start()
        #expect(updater.startedChannels == [["beta"]])
    }

    @Test func theMenuItemFollowsTheEngine() {
        let updater = FakeAppUpdater()
        let store = store(updater, .available)
        store.start()
        updater.onCanCheckForUpdatesChange?(false)
        #expect(!store.canCheckForUpdates)
        store.checkForUpdates()
        #expect(updater.checks == 0)
        updater.onCanCheckForUpdatesChange?(true)
        store.checkForUpdates()
        #expect(updater.checks == 1)
    }

    @Test func theSwitchWritesToTheEngine() {
        let updater = FakeAppUpdater()
        let store = store(updater, .available)
        store.start()
        #expect(store.automaticallyChecksForUpdates)
        store.automaticallyChecksForUpdates = false
        #expect(!updater.automaticallyChecksForUpdates)
    }

    @Test func anEngineThatFailsToStartLeavesTheMenuItemDisabled() {
        let updater = FakeAppUpdater()
        updater.startError = StartFailure()
        let store = store(updater, .available)
        store.start()
        #expect(!store.isRunning)
        #expect(!store.canCheckForUpdates)
        #expect(store.unavailableExplanation == "The updater could not start.")
    }

    @Test func theSparkleEngineIsOffByDefaultInTheTestProcess() {
        // The shared store resolves from the test host bundle, which has no
        // feed URL: it must never start Sparkle in tests.
        let availability = AppUpdatePolicy.availability(
            identity: .current, version: RafuBuildInformation.version, bundle: .main)
        #expect(!availability.isAvailable)
    }
}
