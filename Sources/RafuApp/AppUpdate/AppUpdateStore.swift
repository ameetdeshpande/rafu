import Foundation
import OSLog
import Observation
import RafuCore

/// The app-level update state shared by the app menu and the Settings
/// section. It applies the guards of `AppUpdatePolicy` and then starts the
/// update engine. One store serves every window.
@Observable
final class AppUpdateStore {
    static let shared = AppUpdateStore(
        updater: SparkleAppUpdater(),
        availability: {
            AppUpdatePolicy.availability(
                identity: .current, version: RafuBuildInformation.version, bundle: .main)
        },
        version: RafuBuildInformation.version)

    /// Why the updater can or cannot start. `nil` until `start()`.
    private(set) var availability: AppUpdateAvailability?
    /// True after the engine started without an error.
    private(set) var isRunning = false
    /// False while a check or an install is in progress, and always false
    /// when the engine did not start. Drives "Check for Updates…".
    private(set) var canCheckForUpdates = false
    /// The "Check for updates automatically" switch.
    var automaticallyChecksForUpdates: Bool {
        didSet {
            guard automaticallyChecksForUpdates != oldValue else { return }
            updater.automaticallyChecksForUpdates = automaticallyChecksForUpdates
        }
    }

    let version: String

    @ObservationIgnored private let updater: any AppUpdater
    @ObservationIgnored private let resolveAvailability: () -> AppUpdateAvailability
    @ObservationIgnored private let logger = Logger(
        subsystem: "dev.vatsalsaglani.rafu", category: "AppUpdate")

    init(
        updater: any AppUpdater,
        availability: @escaping () -> AppUpdateAvailability,
        version: String
    ) {
        self.updater = updater
        self.resolveAvailability = availability
        self.version = version
        self.automaticallyChecksForUpdates = updater.automaticallyChecksForUpdates
    }

    /// Applies the guards and starts the engine one time. A copy that must
    /// not update makes no engine object and no network request.
    func start() {
        guard availability == nil else { return }
        let availability = resolveAvailability()
        self.availability = availability
        guard availability.isAvailable else {
            logger.info(
                "Updater not started: \(String(describing: availability), privacy: .public)")
            return
        }
        updater.onCanCheckForUpdatesChange = { [weak self] canCheck in
            self?.canCheckForUpdates = canCheck
        }
        do {
            try updater.start(allowedChannels: AppUpdatePolicy.allowedChannels(for: version))
            isRunning = true
            canCheckForUpdates = true
            automaticallyChecksForUpdates = updater.automaticallyChecksForUpdates
        } catch {
            updater.onCanCheckForUpdatesChange = nil
            logger.error("Updater did not start: \(error.localizedDescription, privacy: .public)")
        }
    }

    /// The menu item and the Settings button.
    func checkForUpdates() {
        guard isRunning, canCheckForUpdates else { return }
        updater.checkForUpdates()
    }

    /// The text under the Settings switch when the updater does not run.
    var unavailableExplanation: String? {
        switch availability {
        case .available: isRunning ? nil : "The updater could not start."
        case .lightning: "Rafu Lightning does not update itself."
        case .developmentBuild: "Development builds do not update themselves."
        case .notConfigured: "Updates are not set up in this build."
        case nil: nil
        }
    }
}
