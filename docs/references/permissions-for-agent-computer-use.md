# Permissions for agent computer use

- Applies to: `Sources/RafuApp/Permissions/**`, `Sources/RafuApp/Settings/SettingsPaneNavigation.swift`,
  `Sources/RafuApp/Settings/RafuSettingsView.swift`, `Sources/RafuApp/AppUpdate/AppMover.swift` (`AppRelauncher`),
  and `script/build_and_run.sh` (`NSAppleEventsUsageDescription`).
- Last verified: macOS 27.2 / Xcode 27.2 / Swift 6.2, 2026-12-05.

## Rule or observed behavior

1. **TCC charges terminal child processes to Rafu.** On macOS, `tccd` attributes a permission request from a process
   started inside a Rafu terminal to Rafu. An agent that launches its own helper app with `/usr/bin/open` receives its
   own TCC entry instead. Because any program running in a Rafu terminal can use an Accessibility or Screen Recording
   grant given to Rafu, the Accessibility and Screen Recording rows and the floating guide panel must display:
   `"Each program that runs in a Rafu terminal can use this permission."`
2. **Swift 6.2 concurrency and `kAXTrustedCheckOptionPrompt`.** Storing a `CFString` (such as
   `kAXTrustedCheckOptionPrompt.takeUnretainedValue()`) in a `static let` triggers `#MutableGlobalVariable` under
   Swift 6.2 strict concurrency because `CFString` is not `Sendable`. Store `"AXTrustedCheckOptionPrompt"` as a `String`
   constant and bridge `[key as CFString: true] as CFDictionary` inside the `@MainActor` call site
   (`LiveSystemPermissionStatus.requestAccessibility()`).
3. **System Settings deep links on macOS 27.**
   - `x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility` opens the pane titled
     **"Device Control and Data Access"** on macOS 27 (verified in
     [`canvas-native-boundaries.md`](canvas-native-boundaries.md)).
   - `Privacy_ScreenCapture`, `Privacy_Automation`, `Privacy_Microphone`, and `Privacy_AudioCapture` are used for the
     other four rows (`SystemPermissionAnchor.settingsURL`). Live click verification on macOS 27.2 is still open for
     those four anchors.
4. **What macOS forbids and how the older-copy state works.** macOS does not allow Rafu to toggle privacy switches, read
   the System Settings list, or edit TCC directly. Under ad-hoc signing, every update changes Rafu's `cdhash`, leaving
   an older entry toggled on in System Settings that no longer applies. `PermissionGuideStore` records the version in
   which each permission was last allowed (`permissions.accessibility.allowedInVersion` and
   `permissions.screenRecording.allowedInVersion`, per app copy). When live status reads `false` and the stored version
   differs from `AppVersionChange.thisLaunch.current` (or `isUpdate` is true), the UI shows
   `"Allowed for an older copy of Rafu"` with remove-and-add steps.
5. **Floating guide panel and keyboard fallback.** `PermissionGuidePanelController` presents a non-activating floating
   `NSPanel` (`hidesOnDeactivate = false`) with an AppKit drag source (`PermissionBundleDragNSView`) that drags
   `Bundle.main.bundleURL` as an `NSURL`, plus a `Show in Finder` button for keyboard-only and VoiceOver users. While
   open, it rechecks status on `NSApplication.didBecomeActiveNotification` and on a 2-second timer.
6. **Reset via `/usr/bin/tccutil`.** After a `RafuConfirmPopup` confirmation, `"Remove Old Entry…"` runs
   `/usr/bin/tccutil` with `["reset", "<Accessibility|ScreenCapture>", "<Bundle.main.bundleIdentifier>"]`. It never
   runs `sudo` and refuses an empty bundle ID. On exit 0, Rafu clears the stored version marker.
7. **Restart via `AppRelauncher`.** Screen Recording requires a restart to take effect. `"Restart Rafu"` confirms with
   `RafuConfirmPopup` (`"All terminals and agents in Rafu stop."`) and launches `AppRelauncher` (a fixed `/bin/sh -c`
   script taking the PID and bundle path as arguments, waiting up to 30 seconds for `kill -0` to fail, then calling
   `/usr/bin/open`) before `NSApp.terminate(nil)`. Do not replace this with a fixed `sleep 1`: quit can pause on a save
   prompt.
8. **Apple Events usage text.** `script/build_and_run.sh` sets `NSAppleEventsUsageDescription` to cover both Now
   Playing and terminal programs:
   `"Rafu sends Apple Events to Music and Spotify when you use Now Playing in the notch, and when a program that runs in a Rafu terminal controls another app."`

## Why it matters

- Ad-hoc updates break Accessibility and Screen Recording silently; without the version marker and drag guide, users
  toggle the stale switch off and on and see no effect.
- Storing `CFString` globals breaks Swift 6.2 strict concurrency builds; the `String`-to-`CFString` bridge pattern keeps
  `LiveSystemPermissionStatus` warning-free and `Sendable`.
- Keeping TCC and `Process` calls behind `SystemPermissionStatus` and `PermissionSystemActions` prevents tests from
  triggering macOS permission dialogs or resetting the host Mac's TCC database.

## Reproduction or evidence

- TCC attribution of terminal child processes and `open`-launched helper apps: verified in `tccd` logs in
  [`meeting-audio-capture.md`](meeting-audio-capture.md) (line 114).
- `tccutil reset` without a password: coordinator ran
  `/usr/bin/tccutil reset ScreenCapture dev.vatsalsaglani.rafu.lightning` on macOS 27.2; it exited 0 without prompting
  for a password. `Accessibility` was not run directly (same system TCC database; probable).
- `Swift 6.2` `CFString` global diagnostic: observed while implementing `LiveSystemPermissionStatus` in the Permissions
  pane work package; resolved with `private static let axTrustedCheckOptionPromptKey = "AXTrustedCheckOptionPrompt"`.
- Unit tests (`PermissionGuidePolicyTests`, `PermissionGuideStoreTests`, `SettingsPresentationTests`): all passed on
  macOS 27.2 / Xcode 27.2 / Swift 6.2.

## Verification

```bash
swift test --filter "PermissionGuide|SettingsPresentationTests"
./script/build_and_run.sh --verify
```

Manual checks still open on Rafu Lightning (macOS 27.2): confirm `tccutil reset Accessibility dev.vatsalsaglani.rafu.lightning`
without a password; confirm all five System Settings links; drag the icon from the floating guide panel into
Accessibility and Screen Recording; verify the older-copy flow after a rebuild; verify Screen Recording takes effect
after `"Restart Rafu"`; check second-window, Full Keyboard Access, and VoiceOver behavior.

## Related code, ADRs, and phases

- Decision: [`0057-permissions-pane-and-terminal-computer-use.md`](../decisions/0057-permissions-pane-and-terminal-computer-use.md)
  (Permissions pane and Rafu as the permission holder for terminal programs).
- Code: `Sources/RafuApp/Permissions/`, `Sources/RafuApp/AppUpdate/AppMover.swift`,
  `Sources/RafuApp/Settings/SettingsPaneNavigation.swift`, `Sources/RafuApp/Settings/RafuSettingsView.swift`,
  `script/build_and_run.sh`.
- Related notes: [`meeting-audio-capture.md`](meeting-audio-capture.md),
  [`microphone-permission-listing.md`](microphone-permission-listing.md),
  [`canvas-native-boundaries.md`](canvas-native-boundaries.md).
