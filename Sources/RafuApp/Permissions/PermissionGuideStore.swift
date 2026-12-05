import Foundation
import Observation
import RafuCore

/// A short outcome notice shown on a permission row or inside the guide panel.
nonisolated struct PermissionActionNotice: Equatable, Sendable {
    let message: String
    let isError: Bool
}

/// Observable state and actions for Settings ▸ Permissions and the floating
/// permission guide panel.
@MainActor
@Observable
final class PermissionGuideStore {
    static let shared = PermissionGuideStore()

    private(set) var accessibilityStatus: PermissionRowStatus = .notAllowed
    private(set) var screenRecordingStatus: PermissionRowStatus = .notAllowed
    private(set) var microphoneAccess: SystemMicrophoneAccess = .notAsked
    private(set) var resettingPermission: ManagedPermission?
    private(set) var notices: [ManagedPermission: PermissionActionNotice] = [:]
    private(set) var restartError: String?

    let appName: String
    let bundleURL: URL
    let bundleIdentifier: String?

    @ObservationIgnored private let systemStatus: any SystemPermissionStatus
    @ObservationIgnored private let actions: any PermissionSystemActions
    @ObservationIgnored private let defaults: UserDefaults
    @ObservationIgnored private let versionChange: AppVersionChange

    init(
        systemStatus: any SystemPermissionStatus = LiveSystemPermissionStatus(),
        actions: any PermissionSystemActions = LivePermissionSystemActions(),
        defaults: UserDefaults = .standard,
        versionChange: AppVersionChange = AppVersionChange.thisLaunch,
        bundleIdentifier: String? = Bundle.main.bundleIdentifier,
        bundleURL: URL = Bundle.main.bundleURL,
        appName: String = RafuBuildInformation.appName
    ) {
        self.systemStatus = systemStatus
        self.actions = actions
        self.defaults = defaults
        self.versionChange = versionChange
        self.bundleIdentifier = bundleIdentifier
        self.bundleURL = bundleURL
        self.appName = appName
        refresh()
    }

    func status(for permission: ManagedPermission) -> PermissionRowStatus {
        switch permission {
        case .accessibility: accessibilityStatus
        case .screenRecording: screenRecordingStatus
        }
    }

    func notice(for permission: ManagedPermission) -> PermissionActionNotice? {
        notices[permission]
    }

    /// Reads current macOS permission states and updates the per-app-copy
    /// "allowed in version" record. Never triggers a macOS permission prompt.
    func refresh() {
        accessibilityStatus = evaluateAndPersist(
            permission: .accessibility,
            isAllowed: systemStatus.isAccessibilityAllowed())
        screenRecordingStatus = evaluateAndPersist(
            permission: .screenRecording,
            isAllowed: systemStatus.isScreenRecordingAllowed())
        microphoneAccess = systemStatus.microphoneAccess()
    }

    /// Prompts macOS for Accessibility or Screen Recording. Call only from a
    /// user button click.
    func request(_ permission: ManagedPermission) {
        switch permission {
        case .accessibility:
            _ = systemStatus.requestAccessibility()
        case .screenRecording:
            _ = systemStatus.requestScreenRecording()
        }
        refresh()
    }

    /// Prompts macOS for Microphone access. Call only from a user button click.
    func requestMicrophone() async {
        _ = await systemStatus.requestMicrophone()
        refresh()
    }

    func openSystemSettings(for anchor: SystemPermissionAnchor) {
        actions.openURL(anchor.settingsURL)
    }

    func revealAppInFinder() {
        actions.revealInFinder(bundleURL)
    }

    /// Runs `/usr/bin/tccutil reset <service> <current bundle id>` after the
    /// user confirms the dialog. Clears the stored older-version marker on
    /// exit 0 and tells the user to add Rafu again with the guide.
    func removeOldEntry(for permission: ManagedPermission) async {
        guard resettingPermission == nil else { return }
        guard
            let command = PermissionGuidePolicy.tccResetCommand(
                for: permission,
                bundleIdentifier: bundleIdentifier)
        else {
            notices[permission] = PermissionActionNotice(
                message: PermissionGuidePolicy.resetFailureMessage(
                    for: permission, exitStatus: nil, appName: appName),
                isError: true)
            return
        }

        resettingPermission = permission
        defer { resettingPermission = nil }

        do {
            let outcome = try await actions.runCommand(command)
            if outcome.succeeded {
                defaults.removeObject(forKey: permission.allowedInVersionDefaultsKey)
                refresh()
                notices[permission] = PermissionActionNotice(
                    message: PermissionGuidePolicy.resetSuccessMessage(
                        for: permission, appName: appName),
                    isError: false)
            } else {
                refresh()
                notices[permission] = PermissionActionNotice(
                    message: PermissionGuidePolicy.resetFailureMessage(
                        for: permission, exitStatus: outcome.terminationStatus, appName: appName),
                    isError: true)
            }
        } catch {
            refresh()
            notices[permission] = PermissionActionNotice(
                message: PermissionGuidePolicy.resetFailureMessage(
                    for: permission, exitStatus: nil, appName: appName),
                isError: true)
        }
    }

    /// Launches the detached relaunch helper for the current `.app` bundle and
    /// terminates this process. Never terminates if the helper fails to start.
    func restartApp() {
        restartError = nil
        guard let command = PermissionGuidePolicy.relaunchCommand(bundleURL: bundleURL) else {
            restartError =
                "Rafu can restart only when it runs as an app bundle. Quit and open \(appName) again."
            return
        }
        do {
            try actions.launchDetached(command)
            actions.terminateApp()
        } catch {
            restartError =
                "Rafu could not start the restart helper. Quit and open \(appName) again."
        }
    }

    private func evaluateAndPersist(
        permission: ManagedPermission,
        isAllowed: Bool
    ) -> PermissionRowStatus {
        let key = permission.allowedInVersionDefaultsKey
        let storedVersion = defaults.string(forKey: key)
        let evaluated = PermissionGuidePolicy.status(
            isAllowed: isAllowed,
            allowedInVersion: storedVersion,
            versionChange: versionChange)

        if isAllowed {
            if storedVersion != versionChange.current {
                defaults.set(versionChange.current, forKey: key)
            }
            notices[permission] = nil
        } else if PermissionGuidePolicy.shouldClearStoredVersion(
            isAllowed: isAllowed,
            allowedInVersion: storedVersion,
            versionChange: versionChange)
        {
            defaults.removeObject(forKey: key)
        }

        return evaluated
    }
}
