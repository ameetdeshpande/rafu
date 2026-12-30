# Native Windows workspace and Canvas

Accepted for the first Windows build on 2026-12-30.

The macOS workbench relies on SwiftUI, AppKit, Darwin and TextKit. The Windows version needs a native executable with a small runtime and an interactive board. The user requested Rust and a modern Windows interface.

Keep the existing SwiftPM workspace for Apple platforms. Build the Windows target from [windows/](../../windows/) as a separate Rust package. Use eframe with the Glow renderer for a native window, egui for immediate-mode controls and card drawing, and rfd for the system folder picker. Use system Segoe UI and Consolas where available. This avoids a browser process. It also places responsibility for keyboard access, text behavior and drawing on the Windows implementation. Reconsider the renderer if measurements show poor startup, compatibility or input latency.

The [workspace Canvas decision](0025-workspace-canvas-and-app-previews.md) guides the card interactions and limits. The Windows version starts with local file references, notes and visual links. Store a board under the current user's local app data. Restore references without running commands. File and board saves compare the old contents and stage writes in the same directory. The comparison and replacement are separate operations, so concurrent writers still require care.

The [Windows build and acceptance guide](../../windows/README.md) lists the supported actions and checks. No macOS deployment, signing, or package settings change.

## Windows expansion

The user requested the existing workbench on Windows, including multiple terminals on the spatial board. The Windows entry tab retains the requested Canvas name. Named boards use Ensemble. This platform exception leaves macOS labels unchanged.

One terminal card owns a session. A group layout holds references to the same cards. On Windows, create a pseudo console and attach the child through the extended startup attribute list. The layout contains shell type and pane geometry. Sessions, commands, credentials and output remain transient. Wine 10 leaves standard handles attached to the parent. Reopen console devices for its built-in Command Prompt only. This workaround uses a fixed command with no interpolated content. Keep Windows tests separate from Wine tests.

Store the local session and recent folders under the user profile. Keep meeting recordings outside the workspace. The optional Windows speech recognition adapter uses local Windows PowerShell and System.Speech. Only the user starts recording and transcription. The Windows media control queries the active session when the user opens its control. A manual language server runs only after the user selects an executable and requests startup.

The Windows provider dialog persists named configurations without a key. The user previews the server and JSON request. A connection check sends a fixed prompt, independent of the workspace. A commit draft sends the reviewed staged patch on a separate action. Provider keys are entered per request. HTTP is restricted to explicit loopback endpoints. Requests disable proxies and redirects. The app never starts a provider test, publishes a repository or sends workspace contents as a side effect of startup.

The [coverage and VM checklist](../../windows/PARITY.md) records platform differences. Full feature parity and native Windows performance are open acceptance items.

## Windows 0.2.1 test candidate

Use explicit opt-in MCP launch configuration for fresh Codex and Claude Code terminals. This Windows implementation uses a terminal-scoped pull inbox. An authenticated client must register before a user can connect it. It does not provide the exact thread routing or provider push delivery of the [macOS live session design](0026-canvas-live-session-links.md). Each prepared terminal gets a local-only listener and a random 256-bit capability through its environment. The CLI and its subprocesses are in the trust boundary. Never put the capability in arguments, files or logs. The bridge has no command, file or provider tools. Revocation, timeout and application exit drop outstanding work. On restart, permissions return to Ask and saved lines have no live route.

Use named role, agent and profile references for restored terminals. Never serialize their arguments, environment, communications or session handles. A fresh agent start resolves the current profile. Windows must verify the working directory after removing a verbatim drive prefix and before creating the process. Stop if a local path cannot round-trip. Avoid UNC fallback in CMD descendants.

Use a private Windows job for interactive agents with owned process trees. Assign the suspended process before it can start children. Ordinary shells, authentication actions and shared OpenCode launches retain direct-child ownership. Closing these terminals targets only the owned frontend. OpenCode 2.7.0 has a [shared service](https://github.com/anomalyco/opencode/blob/v2.7.0/packages/client/src/effect/service.ts) and a [standalone mode](https://github.com/anomalyco/opencode/blob/v2.7.0/packages/cli-rs/crates/service/src/standalone.rs). Use the latter only on explicit selection. Do not stop a server by image name or parent PID.

Use AccessKit with egui for Windows UI Automation, and a bounded overview instead of rendering interactive terminals below readable scale. Support streaming only for a user-reviewed provider draft. No change to the one-request key policy. See [the Windows QA register](../issues/windows-0.2.0-qa.md) for evidence and outstanding native checks.

## Windows 0.2.2 portable build

The [guest rerun](../issues/windows-0.2.1-vm-retest.md) identified a missing runtime DLL, input going to an internal window, collapsed terminal panes and ambiguous names. Use the static MSVC runtime for the x64 portable package. Inspect the imports and verify the downloaded archive and loader in CI. The user can run the same loader check without opening a workspace. The interactive smoke script must verify the visible foreground window on each input.

Keep split ratios in the saved layout. When the tree cannot fit, show the selected pane at full width and keep the other sessions alive. Use one embedded, licensed CJK fallback for both font families. Expose only visible terminal output to accessibility clients. The test report omits terminal contents.

Reject mapped network drives at the terminal boundary. An ordinary OpenCode launch owns the client. A private interactive launch owns its job. The inbox indicator reports pending receipt without injecting input or changing approval defaults. See [the verification report](../issues/windows-0.2.2-qa.md) for the distinction between automated tests and guest acceptance.

## Windows 0.2.3 Ensemble and message pickup

Keep the old storage directory for compatibility. Mark automatic terminal grids and preserve manually placed cards and old files until the user requests a layout change. Check local volumes before resolving paths and again after resolution. Exclude remote, unknown and missing drives.

Extend the pull inbox with a separate, default-off Claude development channel for new interactive launches. Use a named Rafu server, require the CLI's own consent and never relay permissions. The bidirectional helper can send a fixed notification with an approved message ID. No peer text travels in the notice. Fetch by ID and require an explicit acknowledgement. Keep one outstanding signal per recipient. Allow one direct reply, then require review for further sends after a wake. Off, disconnect and timeout cancel pickup. Do not synthesize input. Client consent, scheduling and model completion are outside the broker's control.

See the [Grok sign-in decision](0060-windows-grok-sign-in.md) for the separate account check and the [Windows 11 regression](../issues/windows-0.2.2-vm-regression.md) for the previous release observations.
