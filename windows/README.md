# Rafu for Windows

Rafu is a Rust desktop application for local workspaces. It uses egui, the system graphics driver and the Windows pseudo console. The portable package contains an unsigned x64 executable. It does not install a service or run commands when it restores the workspace.

## Start here

1. Extract the ZIP to a local folder. Start **Rafu.exe**.
2. Select **Open folder**, drop a folder onto the window, or pass its path at launch. For example, run `.\Rafu.exe "C:\Projects\demo"`.
3. Select **New terminal** in the empty workspace or **+ Terminal** above the board. **Ctrl+T** works in an open workspace. **Terminals** lists the sessions on the current board.
4. Use Command Prompt or choose Windows PowerShell in the board toolbar. Double-click a terminal header to use a full tab. Select **Split right** or **Split down** to work in several shells. Each pane and its card share a live process.
5. Select **Canvas** to return to the board. Save the layout with **Ctrl+S**. After a restart, use **Start shell** to start a new process in a saved pane.

Use a current Windows graphics driver with OpenGL support. The x64 build may require emulation on Windows 11 Arm. If Git for Windows is on PATH, the **Git** page can inspect and change a repository. GitHub publishing also requires the GitHub CLI and a signed-in account. Agent commands require separate CLI installations.

## Controls

| Task | Controls |
| --- | --- |
| Folder and recent workspaces | Ctrl+O, Recent, Files > Folders |
| Show or hide sidebar | Ctrl+B |
| Commands and quick open | Ctrl+Shift+P, Ctrl+P |
| Files, project search, Git, terminals | Ctrl+1 through Ctrl+4 |
| Agent launcher, profiles, history | Ctrl+5 through Ctrl+7 |
| Return to board | Ctrl+0 |
| Add a note | Ctrl+N |
| Create an Ensemble, drawing, diagram, generated view or web link | Menu with the current Ensemble name |
| Add a workspace file or image | Select + beside its name, or drop it onto the board |
| Move, resize, pan, zoom | Drag the header, corner or background. Use the wheel over the background |
| Connect or disconnect cards | Select Link and then another header |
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

## AI providers

Select **AI providers** on the status bar. Choose OpenAI, Anthropic, Google Gemini or a compatible Responses or Chat Completions endpoint. Enter the exact model ID allowed by your account. The prefilled values come from the macOS app. Each provider decides which models your account can use.

Save a named configuration to reuse the model, endpoint and token limit. Use a URL without credentials, query parameters or secrets in the path. Use HTTPS for remote servers. HTTP is accepted for loopback endpoints. Keys go in the password box after preview. They are used for one request and are excluded from the saved configuration. The compatible endpoints permit an empty key.

**Preview connection test** shows a fixed request for the reply “Rafu live!”. **Send test** contacts the displayed provider and may incur charges. A different reply, malformed JSON, refused redirects and HTTP errors fail the check. The test contains no workspace content. In **Git**, **Draft with AI** uses a separate request with a staged patch. Review and redact it before sending. A draft never commits or publishes by itself.

An agent terminal uses the CLI account you choose in **Agents**. It does not use these provider settings. Meeting questions use a separate process and an explicit review.

## Local data and limits

Rafu saves its settings and meeting library below `%LOCALAPPDATA%\Rafu`. Board data lives in the Canvas subfolder. Notes, paths, diagrams and layout are plain text. File previews, terminal output and running processes are excluded. The board format differs from macOS. You can store ten Ensembles per workspace and 100 cards and 200 links per board. Each terminal group can have ten panes.

Select **Meetings** to manage local recordings. Obtain consent before recording. System sound can include audio from unrelated applications. Windows microphone access and installed speech recognizers determine the available functions. Meeting files stay outside the project. Review the export destination and any provider request.

See [Windows coverage](PARITY.md) for the remaining differences and test requirements.

## Test on Windows 11

The optional interactive test opens a fresh temporary folder and sends keystrokes to the window it starts. Keep it in front. Do not type during the test. From the extracted directory run this command in PowerShell.

```powershell
.\WindowsSmoke.ps1
```

If running from the source tree, pass the executable explicitly.

```powershell
.\tests\WindowsSmoke.ps1 -Executable .\target\release\rafu.exe
```

The script checks two terminal-created files. It prints the test directory and leaves the window open for inspection. The JSON report records the executable hash, architecture, input-idle time and process memory. Input-idle time does not measure the first rendered frame. Compare memory on the same machine and workspace. Close the test window when finished.

## Build from source

Install stable Rust for x64 MSVC, Visual Studio Build Tools with **Desktop development with C++**, the Windows SDK and Git for Windows. Run from the repository's windows folder.

```powershell
cargo test --locked
cargo build --locked --release
.\target\release\rafu.exe ..
```

The Windows workflow builds on Windows Server and packages a portable artifact. Its script syntax check does not exercise an interactive Windows 11 desktop.
