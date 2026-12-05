import Foundation
import RafuCore

/// A macOS privacy permission that Rafu can read, request on click, reset
/// after an update, and guide the user through in a floating panel.
nonisolated enum ManagedPermission: String, CaseIterable, Identifiable, Hashable, Sendable {
    case accessibility
    case screenRecording

    var id: String { rawValue }

    var title: String {
        switch self {
        case .accessibility: "Accessibility"
        case .screenRecording: "Screen Recording"
        }
    }

    var purposeText: String {
        switch self {
        case .accessibility:
            "Lets programs in Rafu terminals move the pointer, click, and type in other apps."
        case .screenRecording:
            "Lets programs in Rafu terminals capture screenshots of the screen."
        }
    }

    var tccServiceName: String {
        switch self {
        case .accessibility: "Accessibility"
        case .screenRecording: "ScreenCapture"
        }
    }

    var allowedInVersionDefaultsKey: String {
        "permissions.\(rawValue).allowedInVersion"
    }

    var requiresRestartAfterGrant: Bool {
        switch self {
        case .accessibility: false
        case .screenRecording: true
        }
    }
}

/// Every privacy pane that Settings ▸ Permissions can open in System Settings.
nonisolated enum SystemPermissionAnchor: String, CaseIterable, Identifiable, Hashable, Sendable {
    case accessibility
    case screenRecording
    case automation
    case microphone
    case systemAudio

    var id: String { rawValue }

    var settingsURL: URL {
        switch self {
        case .accessibility:
            URL(
                string:
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")!
        case .screenRecording:
            URL(
                string:
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")!
        case .automation:
            URL(
                string:
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation")!
        case .microphone:
            URL(
                string:
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")!
        case .systemAudio:
            URL(
                string:
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture")!
        }
    }

    init(_ permission: ManagedPermission) {
        switch permission {
        case .accessibility: self = .accessibility
        case .screenRecording: self = .screenRecording
        }
    }
}

/// Microphone authorization state reported by AVFoundation.
nonisolated enum SystemMicrophoneAccess: Equatable, Sendable {
    case allowed
    case notAsked
    case denied
}

/// Evaluated state for a permission with a live macOS status check.
nonisolated enum PermissionRowStatus: Equatable, Sendable {
    case allowed
    case notAllowed
    case allowedForOlderCopy(previousVersion: String)

    var isAllowed: Bool {
        if case .allowed = self { return true }
        return false
    }

    var isOlderCopy: Bool {
        if case .allowedForOlderCopy = self { return true }
        return false
    }
}

/// Visual tone for a permission badge. Always paired with a word and an icon.
nonisolated enum PermissionStatusTone: Equatable, Sendable {
    case positive
    case warning
    case muted
}

/// Accessible word, SF Symbol name, and semantic tone for a permission row.
/// Never communicates state with colour alone.
nonisolated struct PermissionStatusPresentation: Equatable, Sendable {
    let word: String
    let symbolName: String
    let tone: PermissionStatusTone
}

/// An executable path and argument array for a subprocess call.
nonisolated struct PermissionProcessCommand: Equatable, Sendable {
    let executableURL: URL
    let arguments: [String]
}

/// One numbered step in the floating permission guide panel.
nonisolated struct PermissionGuideStep: Identifiable, Equatable, Sendable {
    let number: Int
    let text: String

    var id: Int { number }
}

/// Confirmation copy for a destructive permission action.
nonisolated struct PermissionConfirmationCopy: Equatable, Sendable {
    let title: String
    let message: String
    let confirmButtonTitle: String
}

/// Pure policy for permission states, words, System Settings links, guide
/// steps, and subprocess argument arrays.
nonisolated enum PermissionGuidePolicy {
    /// Mandatory risk warning shown on the Accessibility and Screen Recording
    /// rows and inside the guide panel.
    static let terminalRiskNotice =
        "Each program that runs in a Rafu terminal can use this permission."

    /// Explains how macOS attributes permissions for terminal programs and
    /// separate helper apps launched with `open`.
    static let helperAppNote =
        "Programs started in a Rafu terminal use Rafu's entry. An agent that opens its own helper app with open gets its own entry."

    /// Explains why Screen Recording needs a restart.
    static let screenRecordingRestartNote =
        "Screen Recording takes effect after you restart Rafu."

    /// Note for Automation (no public macOS status API).
    static let automationDescription =
        "Lets Rafu control Music and Spotify for Now Playing, and lets programs in Rafu terminals control other apps. macOS has no status check for Automation."

    /// Note for Microphone.
    static let microphoneDescription =
        "Used by Voice and Meetings only when you start them."

    /// Note for System Audio (no public macOS status API).
    static let systemAudioDescription =
        "Used by Meetings to record call audio when you start a recording. macOS has no status check for System Audio."

    /// Evaluates the displayed status from the live macOS check, the version in
    /// which this app copy last saw the permission allowed, and the launch
    /// version change.
    static func status(
        isAllowed: Bool,
        allowedInVersion: String?,
        versionChange: AppVersionChange
    ) -> PermissionRowStatus {
        if isAllowed {
            return .allowed
        }
        if let allowedInVersion, !allowedInVersion.isEmpty,
            versionChange.isUpdate || allowedInVersion != versionChange.current
        {
            return .allowedForOlderCopy(previousVersion: allowedInVersion)
        }
        return .notAllowed
    }

    /// True when the user revoked the permission inside the current version
    /// (not after an update), so the stored allowed version should be cleared.
    static func shouldClearStoredVersion(
        isAllowed: Bool,
        allowedInVersion: String?,
        versionChange: AppVersionChange
    ) -> Bool {
        guard !isAllowed, let allowedInVersion, !allowedInVersion.isEmpty else { return false }
        return !versionChange.isUpdate && allowedInVersion == versionChange.current
    }

    static func presentation(for status: PermissionRowStatus) -> PermissionStatusPresentation {
        switch status {
        case .allowed:
            PermissionStatusPresentation(
                word: "Allowed",
                symbolName: "checkmark.circle.fill",
                tone: .positive)
        case .notAllowed:
            PermissionStatusPresentation(
                word: "Not allowed",
                symbolName: "xmark.circle",
                tone: .muted)
        case .allowedForOlderCopy:
            PermissionStatusPresentation(
                word: "Allowed for an older copy of Rafu",
                symbolName: "exclamationmark.triangle.fill",
                tone: .warning)
        }
    }

    static func microphonePresentation(
        for access: SystemMicrophoneAccess
    ) -> PermissionStatusPresentation {
        switch access {
        case .allowed:
            PermissionStatusPresentation(
                word: "Allowed",
                symbolName: "checkmark.circle.fill",
                tone: .positive)
        case .notAsked:
            PermissionStatusPresentation(
                word: "Not requested",
                symbolName: "questionmark.circle",
                tone: .muted)
        case .denied:
            PermissionStatusPresentation(
                word: "Not allowed",
                symbolName: "xmark.circle",
                tone: .muted)
        }
    }

    static let managedInSystemSettingsPresentation = PermissionStatusPresentation(
        word: "Check in System Settings",
        symbolName: "info.circle",
        tone: .muted)

    /// Numbered steps shown in the floating guide panel.
    static func guideSteps(
        for permission: ManagedPermission,
        status: PermissionRowStatus,
        appName: String
    ) -> [PermissionGuideStep] {
        let lines: [String]
        switch status {
        case .allowed:
            if permission.requiresRestartAfterGrant {
                lines = [
                    "\(appName) has \(permission.title) permission.",
                    "If you just turned it on, click Restart Rafu so Screen Recording takes effect.",
                ]
            } else {
                lines = ["\(appName) has \(permission.title) permission."]
            }

        case .allowedForOlderCopy:
            var oldCopyLines = [
                "Click Open System Settings, or click Remove Old Entry… to clear the older entry first.",
                "Select \(appName) in the list and click the minus button. Then drag this icon into the list.",
                "Turn on the switch next to \(appName).",
            ]
            if permission.requiresRestartAfterGrant {
                oldCopyLines.append("Click Restart Rafu so Screen Recording takes effect.")
            }
            lines = oldCopyLines

        case .notAllowed:
            var freshLines = [
                "Click Ask macOS or Open System Settings to open the \(permission.title) list.",
                "Drag this icon into the list, or click the plus button and select \(appName).",
                "Turn on the switch next to \(appName).",
            ]
            if permission.requiresRestartAfterGrant {
                freshLines.append("Click Restart Rafu so Screen Recording takes effect.")
            }
            lines = freshLines
        }
        return lines.enumerated().map { index, text in
            PermissionGuideStep(number: index + 1, text: text)
        }
    }

    /// Builds `/usr/bin/tccutil reset <Accessibility|ScreenCapture> <bundleID>`.
    /// Returns `nil` when `bundleIdentifier` is missing or empty so Rafu never
    /// runs a broad or malformed reset.
    static func tccResetCommand(
        for permission: ManagedPermission,
        bundleIdentifier: String?
    ) -> PermissionProcessCommand? {
        guard
            let bundleIdentifier = bundleIdentifier?.trimmingCharacters(
                in: .whitespacesAndNewlines),
            !bundleIdentifier.isEmpty
        else {
            return nil
        }
        return PermissionProcessCommand(
            executableURL: URL(fileURLWithPath: "/usr/bin/tccutil"),
            arguments: ["reset", permission.tccServiceName, bundleIdentifier]
        )
    }

    /// Builds the relaunch command of `AppRelauncher`: a fixed script that
    /// waits until the process `processIdentifier` has exited, then opens the
    /// bundle. The bundle path is an argument, never part of the script. The
    /// quit can take longer than one second (it can wait for a save), so a
    /// fixed sleep is not safe. Returns `nil` when the URL does not point to
    /// an `.app` bundle.
    static func relaunchCommand(
        bundleURL: URL,
        processIdentifier: Int32 = ProcessInfo.processInfo.processIdentifier
    ) -> PermissionProcessCommand? {
        guard bundleURL.isFileURL, bundleURL.pathExtension == "app", !bundleURL.path.isEmpty else {
            return nil
        }
        return PermissionProcessCommand(
            executableURL: AppRelauncher.executable,
            arguments: AppRelauncher.arguments(
                processIdentifier: processIdentifier, appURL: bundleURL)
        )
    }

    static func resetConfirmation(
        for permission: ManagedPermission,
        appName: String
    ) -> PermissionConfirmationCopy {
        PermissionConfirmationCopy(
            title: "Remove the old \(permission.title) entry?",
            message:
                "Rafu removes the old \(permission.title) entry for \(appName) from macOS. Then open the guide to add \(appName) again.",
            confirmButtonTitle: "Remove Old Entry")
    }

    static func restartConfirmation() -> PermissionConfirmationCopy {
        PermissionConfirmationCopy(
            title: "Restart Rafu?",
            message: "All terminals and agents in Rafu stop.",
            confirmButtonTitle: "Restart Rafu")
    }

    static func resetSuccessMessage(
        for permission: ManagedPermission,
        appName: String
    ) -> String {
        "Old \(permission.title) entry removed. Open the guide and drag \(appName) into System Settings to add it again."
    }

    static func resetFailureMessage(
        for permission: ManagedPermission,
        exitStatus: Int32?,
        appName: String
    ) -> String {
        let detail = exitStatus.map { " (exit \($0))" } ?? ""
        return
            "Rafu could not remove the old \(permission.title) entry\(detail). Open System Settings, select \(appName) in the list, and click the minus button."
    }
}
