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
