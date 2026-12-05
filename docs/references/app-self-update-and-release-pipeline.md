# App self-update and the release pipeline

- Applies to: `Package.swift`, `Sources/RafuCore/AppUpdate/**`, `Sources/RafuApp/AppUpdate/**`,
  `Sources/RafuApp/App/RafuAppCommands.swift`, `script/build_and_run.sh`, `script/Rafu.entitlements`,
  `script/update_appcast.py`, `script/test_update_appcast.py`, `.github/workflows/release.yml`, and
  `.github/workflows/ci.yml`.
- Last verified: macOS 27.2 / Xcode 27.2 / Swift 6.2, 2026-12-05 (build, staging, and unit tests verified locally;
  Developer ID signing, notarization, and live Sparkle update await the Apple Developer Program membership and GitHub
  secrets).

## Rule or observed behavior

### Sparkle framework and tool paths

1. **Staging `Sparkle.framework`.** SwiftPM with `swiftbuild` places the built framework at
   `.build/out/Products/<Config>/Sparkle.framework` (`$BUILD_BIN_DIR/Sparkle.framework`). The binary-target artifact
   checkout lives under `.build/artifacts/sparkle/Sparkle/Sparkle.xcframework/macos-*/Sparkle.framework`.
   `script/build_and_run.sh` searches `RAFU_SPARKLE_FRAMEWORK`, `$BUILD_BIN_DIR/Sparkle.framework`,
   `swift build -c release --show-bin-path`, and `.build/artifacts/*/Sparkle/Sparkle.xcframework/macos-*/Sparkle.framework`,
   and copies it into `Contents/Frameworks/Sparkle.framework` with `ditto` (never `cp -R`, which breaks the versioned
   framework symlinks). Every variant stages it because `RafuApp` links `Sparkle.framework`.
2. **Locating `sign_update`.** Sparkle 2.10.1 includes `sign_update --ed-key-file <file> <zip>` under
   `.build/artifacts/*/Sparkle/bin/sign_update`. `.github/workflows/release.yml` uses that artifact binary first and
   falls back to downloading the exact `Package.resolved` Sparkle release tarball only if absent. The private key is
   written to a temporary file with `umask 077` and removed on step exit.

### Inside-out signing order and entitlements

3. **Signing order.** When signing with a `Developer ID Application` identity (or `RAFU_HARDENED_RUNTIME=1`),
   `script/build_and_run.sh` passes `--options runtime` and a secure `--timestamp` (`--timestamp=none` only for ad-hoc
   `-`) and signs from the inside out:
   1. `Contents/Helpers/rafu-agent-events`
   2. `Contents/Helpers/RafuMeetingsWorker`
   3. `Contents/SharedSupport/bin/rafu` (when Hardened Runtime is active)
   4. `Contents/PlugIns/RafuWidgets.appex` with its own sandbox entitlements
   5. Inside each non-symlink `Sparkle.framework/Versions/*`:
      - `XPCServices/*.xpc` with `--preserve-metadata=entitlements` (preserves Sparkle's Downloader sandbox entitlements)
      - `Autoupdate` and `Updater.app`
      - `Sparkle.framework` itself
   6. `Contents/Helpers/MediaRemoteAdapter.framework`
   7. The `.app` bundle with `script/Rafu.entitlements` (`com.apple.security.device.audio-input` and
      `com.apple.security.automation.apple-events`; no `disable-library-validation`).
   The script then asserts `codesign --verify --deep --strict`, confirms every listed item carries the `runtime` flag,
   and confirms both entitlements are present in `codesign -d --entitlements - --xml`.

### Appcast order and version comparison

4. **Build numbers vs. SemVer.** Sparkle compares `CFBundleVersion` (`RAFU_BUILD_NUMBER`, set to `github.run_number` in
   CI) against `<sparkle:version>`. `CFBundleShortVersionString` holds the SemVer string (`<sparkle:shortVersionString>`).
   `RafuCore`'s `SemanticVersion` is used only to decide whether the running build subscribes to the `beta` channel
   (`AppUpdatePolicy.allowedChannels(for:)`); Rafu does not use Sparkle's deprecated custom version comparator.
5. **Anti-downgrade feed check.** `script/update_appcast.py` requires each new item to have both the highest SemVer 2.0
   version and the highest integer build number in the feed (except when replacing an item with the exact same SemVer).
   Otherwise it exits 1 without modifying `appcast.xml`, failing the release before publication. `.github/workflows/ci.yml`
   runs `python3 -I -m unittest script/test_update_appcast.py` on every push.

### Move to Applications, App Translocation, and quarantine

6. **App Translocation has no public header.** `SecTranslocateCreateOriginalPathForURL` is exported by
   `Security.framework` without a public header. `AppTranslocation.originalURL(of:)` looks it up at runtime with
   `dlopen`/`dlsym` so `MoveToApplicationsPrompt` moves the original bundle rather than the read-only translocated copy.
7. **`FileManager.moveItem` preserves `com.apple.quarantine`.** Moving a quarantined download to `~/Applications` with
   `FileManager` keeps its quarantine attribute, which causes macOS to translocate it again on the next launch. After
   the user explicitly clicks `"Move and Restart"`, `AppMover` runs `/usr/bin/xattr -dr com.apple.quarantine <moved bundle>`
   as an argument array on the moved bundle only, and then relaunches via `AppRelauncher`.

### First-signed-release checklist

8. **Steps required before the first signed and notarized release:**
   1. Receive Apple Developer Program approval and accept agreements in App Store Connect.
   2. Create a `Developer ID Application` certificate, export as `.p12`, and add GitHub secrets:
      `MACOS_CERT_P12_BASE64`, `MACOS_CERT_PASSWORD`, `MACOS_KEYCHAIN_PASSWORD`, `APPLE_TEAM_ID`.
   3. Create an App Store Connect API key for notarization and add GitHub secrets:
      `NOTARY_KEY_P8_BASE64`, `NOTARY_KEY_ID`, `NOTARY_ISSUER_ID`.
   4. Generate the Sparkle EdDSA keypair with `.build/artifacts/sparkle/Sparkle/bin/generate_keys` (no Apple membership
      needed). Add the private key as GitHub secret `SPARKLE_ED_PRIVATE_KEY` and the public key as repository variable
      `SPARKLE_PUBLIC_ED_KEY` (not a secret).
   5. Publish a test release (for example `release/v0.1.31-beta`) and verify:
      - `codesign --verify --deep --strict --verbose=2 Rafu.app` and `spctl -a -vv -t exec Rafu.app` (`Notarized Developer ID`);
      - Now Playing (`MediaRemoteAdapter.framework` loaded via `/usr/bin/perl`) under Hardened Runtime;
      - WidgetKit extension and App Group behavior;
      - Keychain access and permissions (first signed build looks like a new app once; subsequent signed updates keep
        grants);
      - One real Sparkle update from the previous beta, plus `xattr -lr` on the updated bundle.

## Why it matters

- A single unsigned or untimestamped nested Mach-O causes Apple notarization to reject the entire archive.
- Stripping Sparkle's Downloader XPC entitlements breaks downloads; `--preserve-metadata=entitlements` prevents that.
- Failing a release when any secret group is partially configured prevents shipping a build that appears signed or
  updatable when it is not.

## Reproduction or evidence

- `script/build_and_run.sh` staging and Info.plist assertions verified locally on macOS 27.2 / Xcode 27.2 / Swift 6.2.
- `script/test_update_appcast.py` verifies SemVer order, build-number monotonicity, duplicate replacement, beta channel
  tagging, and archive length matching.
- `AppUpdatePolicyTests`, `SemanticVersionTests`, `AppUpdateStoreTests`, `AppLocationPolicyTests`, and `AppMoverTests`
  verify availability guards, channel selection, Move to Applications policy, quarantine argument array, and
  `AppRelauncher` arguments.

## Verification

```bash
python3 -I -m unittest script/test_update_appcast.py
swift test --filter "AppUpdate|SemanticVersion|AppLocationPolicy|AppMover"
./script/build_and_run.sh --stage
```

## Related code, ADRs, and phases

- Decision: [`0058-app-updates-with-sparkle-and-signed-releases.md`](../decisions/0058-app-updates-with-sparkle-and-signed-releases.md)
  (App self-update with Sparkle 2 and secret-gated signed releases).
- Phase: [`phase-5-hardening-distribution.md`](../plans/phases/phase-5-hardening-distribution.md).
- Related notes: [`build-and-run.md`](build-and-run.md),
  [`app-variants-and-state-isolation.md`](app-variants-and-state-isolation.md).
