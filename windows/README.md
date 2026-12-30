# Rafu for Windows 0.2.4 · test build

Rafu is a Rust desktop application for local workspaces. It uses egui, the system graphics driver and the Windows pseudo console. The portable package contains an unsigned x64 executable. It does not install a service or run commands when it restores the workspace.

Extract this version beside 0.2.3 in a different directory. Both versions use the same local data. Before a migration test, close Rafu and back up the Rafu folder under %LOCALAPPDATA%. Use disposable files. Open only one version at a time. To roll back, close Rafu, keep a separate copy of the new data, restore the backup and run the old executable. Named links and per-role model settings change the saved format. Older builds may reject the new file. Keep the backup for rollback.

## Start here

1. Extract all files to a new local folder. The x64 MSVC package links the Visual C++ runtime statically. In the extracted folder, run `powershell.exe -NoProfile -File .\CheckPackage.ps1` for a version, hash and loader check. Compare the ZIP digest with the build record before running code. The loader check uses the local bridge entry point with no session. It does not test the graphics driver.
2. Start **Rafu.exe**. If the loader check reports an error, keep the error code. Extract a fresh copy and check the system architecture. Do not download loose DLL files.
3. Select **Open folder**, drop a folder onto the window, or pass its path at launch. For example, run `.\Rafu.exe "C:\Projects\demo"`.
4. Select **New terminal** in the empty workspace or **+ Terminal** above the board. **Ctrl+T** works in an open workspace. **Terminals** lists the sessions on the current board.
5. Use Command Prompt or choose Windows PowerShell in the board toolbar. Double-click a terminal header to use a full tab. Select **Split right** or **Split down** to work in several shells. Each pane and its card share a live process. When the splits no longer fit, **Show pane** lets you choose a numbered terminal at full width. Widen the window to see the saved splits again.
6. Select **Ensemble** to return to the board. Save the layout with **Ctrl+S**. After a restart, use **Start shell** to start a new process in a saved pane.

New terminals form a grid. **Fit all** adapts an automatic grid to the window. Moving or resizing cards preserves your custom positions. Select **Tidy cards** from the Ensemble menu to arrange an older board. **Undo layout** restores the previous positions. Select an overview card to zoom in. **All tabs** lists hidden tabs.

Windows on Arm uses synchronized OpenGL drawing to reduce artifacts on virtual adapters. Terminal output is batched. For a comparison, launch Rafu with RAFU_GL_SYNC set to 0 for asynchronous drawing or 1 for synchronization. This is a rendering workaround. Check the actual VM display before treating the earlier streaks as fixed.

Use a current Windows graphics driver with OpenGL support. The x64 build may require emulation on Windows 11 Arm. If Git for Windows is on PATH, the **Git** page can inspect and change a repository. GitHub publishing also requires the GitHub CLI and a signed-in account. Agent commands require separate CLI installations.

## Controls

| Task | Controls |
| --- | --- |
| Folder and recent workspaces | Ctrl+O, Recent, Files > Folders |
| Show or hide sidebar | Ctrl+B |
| Commands and quick open | Ctrl+Shift+P, Ctrl+P |
| Files, project search, Git, terminals | Ctrl+1 through Ctrl+4 |
| Agent launcher and profiles, saved lineups, history | Ctrl+5 through Ctrl+7 |
| Next tab or previous tab | Ctrl+Tab or Ctrl+Shift+Tab |
| Return to board | Ctrl+0 |
| Add a note | Ctrl+N |
| Create an Ensemble, drawing, diagram, generated view or web link | Menu with the current Ensemble name |
| Add a workspace file or image | Select + beside its name, or drop it onto the board |
| Move, resize, pan, zoom | Drag the header, corner or background. Use the wheel over the background |
| Connect or disconnect cards | Use Links > Connect cards, or select Link and another header |
| Edit a diagram or generated view | Select the card body, edit the source, check the preview, then Apply |
| Edit a whiteboard | Drag to draw. Right-click to undo the last stroke |
| Create, duplicate, move or rename | Right-click in Files |
| Find, replace, go to line | Ctrl+F, Ctrl+H, Ctrl+G |
| Split an editor | Ctrl+\ |
| Multiple cursors | Ctrl+D, Ctrl+Shift+L, Alt+click |
| Word wrap and Markdown preview | Alt+Z, Ctrl+Shift+V |
| Symbols, definition, references | Ctrl+R, F12, Shift+F12 |
| Save or close a file | Ctrl+S, Ctrl+W |
| Theme and scale | Theme name in the bottom bar |

A dot on a tab indicates unsaved data. Files support UTF-8 and BOM-marked UTF-16 with consistent LF or CRLF line endings up to 4 MiB. A save checks the original content. If a different application changed the file, keep a copy of your edits before reloading it. Project search replaces text in editor buffers. Review those buffers and save the changes you want.

## Terminals and live links

Use **Ctrl+5** to set up agents. Check **Prepare Claude Code, Codex and Grok Build for Rafu MCP** before a fresh launch if you want MCP messaging. The setting applies to new interactive launches in this window. It adds a local MCP server to each launch. Approve only trusted tools in the CLI. **Ctrl+6** opens saved lineups. Start all launches each role separately. Rafu never auto-connects them.

1. Open **Terminals** with **Ctrl+4**. Wait for both ready IDs. If the client does not support or approve the server, no live route exists.
2. Choose **Links** for one terminal and **Connect** for its peer, or use **Links → Connect cards** on the board. Give the link a name. Select **Message link** and save. Open its label and select **Resume messages**. **Visual only** cannot carry messages. A double arrow with **Live · Idle** indicates a ready pair. During delivery a filled arrow points from the sender dot to the recipient. The label gives both names, delivery state and link name. Outstanding messages take priority. The last direction stays visible after delivery and reverses on a reply. Use the label or Links menu to rename, pause, reverse or remove a link. There is one link per card pair. Restored lines are visual until you connect the new sessions.
3. Use **Ask** to review each message here. This is the default for each Ensemble. **Off** blocks messages and cancels outstanding work. **Allow** lets connected clients send a request and a direct reply without review. After a channel wake, additional sends from that recipient need review. It grants no CLI permissions.
4. The sending client calls `list_connections`, then `send_message` with a recipient ID, unique retry key and plain text. Reuse the same key only to retry the same message. Use `message_status` to check the result. The peer must call `receive_message` and then `ack_message` before replying with `reply_to`. The status bar shows messages awaiting receipt. Without automatic pickup, ask the recipient to check its inbox and acknowledge the ID. Acknowledgement confirms client receipt only.
5. Disconnect to revoke the route. Pending or uncollected messages expire after two minutes. Rafu keeps up to 256 records per open Ensemble, 16 active per recipient and 4 KiB per message in memory. Closing the workspace clears this history. The CLI may log what it receives.

**Optional Claude Code wake-up.** Before launching both new Claude terminals, select **Wake Claude on receipt** in Agents. This adds `--dangerously-load-development-channels=server:rafu` for the local Rafu MCP server. Read the Claude development channel prompt and approve only if you trust the installation and project. A wake can start a paid turn. The CLI can disable channels by version, sign-in or policy. Rafu never accepts a permission prompt or types into the terminal.

**MCP connecting** means a helper connected. **MCP · wake requested** means Claude initialized the Rafu server and listed the tools. It cannot confirm consent or a model response. Claude schedules the turn. Only the next approved message ID is signaled. **MCP · inbox only** requires polling, including Codex and Grok Build. Switch to **Off** to cancel outstanding messages. Close the terminals and start new ones without the option to remove the channel. Unchecking the option alone affects future launches.

Claude Code 2.1.356 displayed “server:rafu · no MCP server configured with that name” on a Windows 11 test of 0.2.3. Both idle sessions nevertheless received and acknowledged a real message. If you see this warning, check `/mcp` in that same terminal. Ask the agent to call `list_connections`. An empty peer list is normal before you connect a second session. A successful call proves the server is available. Only a fresh test without manual pickup can demonstrate an automatic wake.

**Three-role example.** In Agents create a Claude Code Builder, a Grok Build Tester with the CLI default, and a second Grok Build role named Review and docs. Run **List models** in Grok and enter a supported ID such as `gpt-6.2-sol` for that role only. Availability depends on the account. Save the lineup. Enable MCP before launching. Connect each pair explicitly and check each link. A manual inbox recipient must call `receive_message`, then `ack_message` for the returned ID. A visual arrow cannot wake a terminal.

The experimental Grok launch uses a temporary definition through the process environment variable `GROK_AGENT` and requests a separate process. The unified service in 2.0.31 rejects the `--agent` option during interactive startup. An explicit Grok agent setting can override the environment fallback. It keeps the user's existing account and configuration. The file contains the helper path, never credentials. Grok can require sign-in, trust or MCP approval. Check the actual tool list and the terminal's MCP state. Do not assume that a command-line option proves registration. Turn off MCP for future starts to use the ordinary CLI launch.

The Windows server exposes five messaging tools. Use `list_connections`, `send_message`, `message_status`, `receive_message` and `ack_message`. The Mac board, terminal orchestration and meeting tools are unavailable here. Rafu adds its server to the prepared Claude, Codex or Grok session only. Ordinary shell commands and the other agent CLIs do not receive this bridge.

Each route identifies a terminal client. Disconnect before switching conversations inside a CLI. For a different conversation, start a fresh terminal. Do not send credentials or sensitive text. Use the bridge only with trusted CLI installations, projects and local accounts. Processes under the same account may access the CLI environment. No authenticated CLI interoperability test has run for this build.

**Restore** leaves every session stopped. Choose **Fresh agent** to use the saved role and its model choice. Ordinary agent cards use the current profile defaults. Use **Start shell** to replace its identity with a regular shell. Old cards that never saved an identity cannot recover it. Launch from the saved lineup. Terminals require a local drive path shorter than 260 UTF-16 units. Network drives and UNC folders are unsupported.

**Cursor CLI** and **Grok Build** are separate choices in Agents. For Cursor, install the Windows CLI and select Refresh. If needed, select the trusted `cursor-agent.cmd` under Executable location. Rafu uses it to locate the included runtime. It never runs either launcher script. Choose **Check version** or **CLI help** before signing in. Select Cursor CLI again in any legacy Cursor roles and save the lineup.

OpenCode can start a shared background service. Rafu only stops the normal frontend. The service controls its own lifetime. **Fresh agent** starts a normal client. With OpenCode 2.7.0, use **Start private session** for a per-client server. Check `opencode service status` before manual shutdown. Use `opencode service stop` only if all clients can stop. See [installation and synthetic CLI checks](AGENTS-TESTS.md).

## Workspace changes

Select the Ensemble name to rename it, tidy cards or undo the layout. Enter saves a name and Escape cancels. Fit all switches to an overview on a crowded board. Select a card to zoom in. Use Ctrl+4 if a terminal is too small to operate.

Project search can include linked folders. Those hits use saved files. Replacement is limited to the current folder. Repeat Find or Preview if results expire. In the editor, compare with disk before reload. Opening a saved file in a new window reads the last saved version. Recycle Bin operations can fail if Windows cannot recycle a file.

## AI providers

Select **AI providers** on the status bar. Choose OpenAI, Anthropic, Google Gemini or a compatible Responses or Chat Completions endpoint. Enter the exact model ID allowed by your account. The prefilled values come from the macOS app. Each provider decides which models your account can use.

Save a named configuration to reuse the model, endpoint and token limit. Use a URL without credentials, query parameters or secrets in the path. Use HTTPS for remote servers. HTTP is accepted for loopback endpoints. Keys go in the password box after preview. They are used for one request and are excluded from the saved configuration. The compatible endpoints permit an empty key.

**Preview connection test** shows a fixed request for the reply “Rafu live!”. **Send test** contacts the displayed provider and may incur charges. A different reply, malformed JSON, refused redirects and HTTP errors fail the check. The test contains no workspace content. In **Git**, **Draft with AI** uses a separate request with a staged patch. Review and redact it before sending. A draft never commits or publishes by itself. Optional streaming shows partial draft text. Cancel discards that text and stops processing at the next read. The connection can take up to 60 seconds to finish. Charges can still apply.

An agent terminal uses the CLI account you choose in **Agents**. It does not use these provider settings. Meeting questions use a separate process and an explicit review.

## Local data and limits

Rafu saves its settings and meeting library below `%LOCALAPPDATA%\Rafu`. Board data lives in the Canvas subfolder. Notes, paths, diagrams and layout are plain text. File previews, terminal output and running processes are excluded. The board format differs from macOS. You can store ten Ensembles per workspace and 100 cards and 200 links per board. Each terminal group can have ten panes.

Select **Meetings** to manage local recordings. Obtain consent before recording. System sound can include audio from unrelated applications. Windows microphone access and installed speech recognizers determine the available functions. Meeting files stay outside the project. Review the export destination and any provider request.

See [Windows coverage](PARITY.md) for the remaining differences and test requirements.

## Test on Windows 11

Run `powershell.exe -NoProfile -File WindowsSmoke.ps1 -CheckOnly` to check the package path and hash. This mode does not start Rafu.

The optional interactive test opens a fresh temporary folder and sends keystrokes to the window it starts. Keep it in front. Do not type during the test. From the extracted directory run this command in PowerShell.

```powershell
.\WindowsSmoke.ps1
```

If running from the source tree, pass the executable explicitly.

```powershell
.\tests\WindowsSmoke.ps1 -Executable .\target\release\rafu.exe
```

The script checks two terminal-created files. It prints the test directory and leaves the window open for inspection. The JSON report records the executable hash, architecture, input-idle time and process memory. Input-idle time does not measure the first rendered frame. Compare memory on the same machine and workspace. Close the test window when finished.

In a separate synthetic workspace, run `.\Accessibility.ps1 -ProcessId <Rafu process ID>` to inspect Windows UI Automation. Add `-ObserveFocusSeconds 30` and move between controls for a focus trace. The report excludes text values and hides unknown names. Repeat for the editor, search, tabs, board, Agents, approvals, dialogs and Meetings. With Narrator on, use Tab, Shift+Tab, arrows, Space, Enter and Escape. Check focus, control names, selected and disabled states, alerts and keyboard reachability. Record blank or inaccessible controls.

## Build from source

Install stable Rust for x64 MSVC, Visual Studio Build Tools with **Desktop development with C++**, the Windows SDK and Git for Windows. Run from the repository's windows folder.

```powershell
cargo test --locked
cargo build --locked --release
.\target\release\rafu.exe ..
```

The Windows workflow builds on Windows Server and packages a portable artifact. It checks DLL imports and tests the downloaded package in both PowerShell versions. Foreground typing needs an interactive desktop.
