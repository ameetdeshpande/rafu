# ADR 0057: Permissions pane and Rafu as the permission holder for terminal programs

- **Status:** Accepted (2026-12-05) on the user's direction ("recommendations for all 14"). **Built on `main`**
  (merge commits `150c8bbe`, `84c9012f`, and `e1b0008e`).
- **Date:** 2026-12-05
- **Related:** [`permissions-for-agent-computer-use.md`](../references/permissions-for-agent-computer-use.md),
  [`meeting-audio-capture.md`](../references/meeting-audio-capture.md),
  [`microphone-permission-listing.md`](../references/microphone-permission-listing.md),
  the decision record about Rafu popups ([`0033-rafu-popup-language.md`](0033-rafu-popup-language.md)),
  and the decision record about app updates with Sparkle ([`0058-app-updates-with-sparkle-and-signed-releases.md`](0058-app-updates-with-sparkle-and-signed-releases.md)).

## Context

Coding agents that run inside Rafu terminals can use computer-use tools that take screenshots or send pointer and key
events. On macOS, TCC charges a permission request from a child process started inside a terminal to the host app that
owns the terminal. Verified evidence in [`meeting-audio-capture.md`](../references/meeting-audio-capture.md) (line 114):
`tccd` attributes a process started in a Rafu terminal to Rafu, while an agent that launches its own helper app with
`open` gets its own TCC entry.

While Rafu is ad-hoc signed, each update changes the code-directory hash (`cdhash`). An older Accessibility or Screen
Recording grant still looks turned on in System Settings, but macOS stops honoring it. Toggling the switch off and on
does not repair it; the user must remove the old entry and add the new app bundle again.

## Decision

1. **Rafu is the permission holder for programs in its terminals, with explicit security text.** Rafu does not ship its
   own computer-use automation, but it holds Accessibility and Screen Recording grants when the user enables them for
   terminal programs. Every Accessibility and Screen Recording row and the floating guide panel must display this exact
   warning:
   > "Each program that runs in a Rafu terminal can use this permission."
   They also note that an agent that launches its own helper app with `open` gets its own entry in System Settings.
2. **Add a dedicated `Settings ▸ Permissions` pane.** `SettingsPane.permissions` (`lock.shield`) sits before
   `SettingsPane.meetings` so Meetings stays the last pane. It shows five rows, each with a state word and an SF Symbol
   icon (never color alone):
   - **Accessibility** (`AXIsProcessTrusted`, click-only `AXIsProcessTrustedWithOptions`);
   - **Screen Recording** (`CGPreflightScreenCaptureAccess`, click-only `CGRequestScreenCaptureAccess`, with restart
     guidance);
   - **Automation** (no public status API: "Check in System Settings" and an Open button);
   - **Microphone** (`AVCaptureDevice.authorizationStatus(for: .audio)`, click-only request when not asked, and buttons
     that open Settings ▸ Voice and Settings ▸ Meetings);
   - **System Audio** (no public status API: "Check in System Settings", Open button, and a button that opens
     Settings ▸ Meetings).
   Input Monitoring and Full Disk Access are not included because agents send events rather than listen globally and do
   not need Full Disk Access.
3. **Respect what macOS forbids.** macOS does not let an app toggle a privacy switch, read the System Settings list, or
   edit the TCC database directly. Rafu only reads live status where an API exists, asks macOS to register Rafu on an
   explicit button click, opens the System Settings pane, and provides a floating guide panel (`PermissionGuidePanel`,
   non-activating `NSPanel`) with a drag source for the current `.app` bundle URL and a `Show in Finder` keyboard and
   VoiceOver fallback.
4. **Detect older-copy entries through a stored version marker.** Because Rafu cannot inspect the System Settings list,
   `PermissionGuideStore` stores the version in which each permission was last allowed
   (`permissions.accessibility.allowedInVersion` and `permissions.screenRecording.allowedInVersion`, per app copy). When
   the live status is `false` and the stored version differs from `AppVersionChange.thisLaunch.current` (or
   `isUpdate` is true), the row shows `"Allowed for an older copy of Rafu"` and the guide gives the remove-and-add
   steps.
5. **Allow confirmed `tccutil reset` for Rafu's own bundle ID only.** On an explicit click on `"Remove Old Entry…"`
   followed by a `RafuConfirmPopup` confirmation sheet, Rafu runs `/usr/bin/tccutil` with the argument array
   `["reset", "<Accessibility|ScreenCapture>", "<Bundle.main.bundleIdentifier>"]` (never `sudo`, never another bundle
   ID, and refused if the bundle ID is empty). On exit 0, Rafu clears the stored version marker and instructs the user
   to add Rafu again with the guide. Coordinator verification on macOS 27.2 confirmed
   `tccutil reset ScreenCapture dev.vatsalsaglani.rafu.lightning` exits 0 without a password; `Accessibility` was not
   run directly (same system TCC database, probable).
6. **Restart through `AppRelauncher` after confirmation.** Screen Recording requires an app restart to take effect.
   `"Restart Rafu"` shows a `RafuConfirmPopup` confirmation (`"Restart Rafu?"` / `"All terminals and agents in Rafu
   stop."`). On confirm, it launches `AppRelauncher` (`/bin/sh -c` with a fixed script and the PID and bundle path as
   arguments) which polls `kill -0` up to 30 seconds for the current process to exit and then runs `/usr/bin/open` on
   the bundle before `NSApp.terminate(nil)` runs. A fixed 1-second sleep was rejected because quit can wait for a save.
7. **Update `NSAppleEventsUsageDescription`.** `script/build_and_run.sh` now sets `NSAppleEventsUsageDescription` to:
   `"Rafu sends Apple Events to Music and Spotify when you use Now Playing in the notch, and when a program that runs in a Rafu terminal controls another app."`

## Alternatives considered

- **Put permissions inside Settings ▸ Agents.** Rejected on user direction: a dedicated Permissions pane gathers
  computer-use, Automation, Microphone, and System Audio in one place while keeping Voice and Meetings setup where it
  already lives.
- **Skip `tccutil reset` and rely only on manual minus-button instructions.** Rejected: when `tccutil` succeeds without
  `sudo`, a confirmed reset removes the stale entry in one step, and the manual steps remain as the fallback on error.
- **Use a fixed `sleep 1; open` relaunch command.** Rejected during final review: a slow quit (such as a save sheet)
  would open a second copy before the first exited.

## Consequences

- Any program started inside a Rafu terminal inherits Accessibility and Screen Recording grants that the user gives to
  Rafu. The mandatory warning makes this trust boundary visible before the user enables the permission.
- Until Developer ID signing is active, each app update breaks existing Accessibility and Screen Recording grants and
  triggers the older-copy flow. Developer ID signing (see the decision record about app updates with Sparkle, ADR 0058)
  eliminates the `cdhash` churn across updates.
- All TCC calls and process launches live behind `SystemPermissionStatus` and `PermissionSystemActions` protocols so
  unit tests run without touching the host TCC database.

## Revisit trigger

Developer ID releases eliminating the ad-hoc `cdhash` break; macOS changing TCC attribution for child processes or
requiring authentication for `tccutil reset Accessibility`.

## Related paths

`Sources/RafuApp/Permissions/PermissionGuidePolicy.swift`, `Sources/RafuApp/Permissions/SystemPermissionStatus.swift`,
`Sources/RafuApp/Permissions/PermissionGuideStore.swift`, `Sources/RafuApp/Permissions/PermissionGuidePanel.swift`,
`Sources/RafuApp/Permissions/PermissionsSettingsSection.swift`, `Sources/RafuApp/AppUpdate/AppMover.swift`
(`AppRelauncher`), `Sources/RafuApp/Settings/SettingsPaneNavigation.swift`,
`Sources/RafuApp/Settings/RafuSettingsView.swift`, `script/build_and_run.sh`.
