# Windows coverage and verification

The Windows app is a separate Rust implementation in development. This checklist compares user actions with the macOS app. A listed implementation can still have defects. Only the verification notes for the downloaded build establish what ran.

| Area | Windows implementation | Remaining differences or checks |
| --- | --- | --- |
| Launch and restore | Folder picker, command-line folder, linked folders, recent and pinned roots, saved layouts, file tabs, sidebar state, window size and optional startup restore | Each linked folder opens in its own window. Linked search is read-only across saved files. New windows reopen saved files and do not transfer live buffers |
| Appearance | Seven bundled theme palettes, UI scale, Segoe UI and Consolas when installed, sidebar toggle | Verify on Windows at multiple DPI settings. System materials, native menus, full keyboard accessibility and custom font options differ |
| Files | Folder tree, create, duplicate, copy and paste in workspace, move, rename, reveal, path copy, folder terminal, drag files onto the board, bounded previews | Recycle Bin guard, query invalidation and manual disk comparison need native testing. No general continuous file reload or complete conflict resolver. Links and reparse points are excluded |
| Editor | Text editing, syntax colors, split panes, multi-cursor actions, Markdown preview, find and replace, regular expressions, navigation and manual language server setup | Bounded language and Markdown subsets. MDX is shown without JSX execution. Formatting covers JSON. Tree-sitter, other formatters and the full server registry differ. Check IME, clipboard and live language servers on Windows |
| Project search | Ignore rules, globs, case, words, regex, replacement review, unsaved buffer edits and undo | Search and replacement limits differ from macOS |
| Spatial board | Ten named Ensembles, pan, zoom, fit, cards, notes, diagrams, whiteboards, links, image previews, editable local JSON dashboards and browser links | Live links need prepared MCP clients and explicit connection. Tidy has a bounded layout undo. File format and general undo differ. No live app browser, interactive generated forms, remote images or agent-controlled view streaming |
| Terminal | New terminal, Command Prompt, Windows PowerShell, tabs, groups, split right or down, movable dividers, bounded scrollback, ANSI colors, copy screen, exit and restart | Verify real Windows console input, special keys, resizing, high output, long-running child cleanup and restore. No full SwiftTerm compatibility, pane parking or process recovery |
| Git | Status, diff, stage, unstage, hunk actions, branch, commit, stash, worktree, local history, remote actions and explicit GitHub publication through gh | Check real Git for Windows, signing, credentials, merge conflicts, and remote operations in a disposable repository. No full macOS review or blame UI |
| AI configuration | Named profiles for OpenAI, Anthropic, Gemini, compatible Responses and Chat Completions. Explicit request preview, test phrase, editable draft and one-request API key | Optional streaming for drafts. No persistent Windows credential vault. Local fixtures cannot establish a live model's availability, cost or account permissions |
| Agents and usage | Local CLI setup checks, profiles, explicit launches, history, local usage data and saved-model selection where supported | No complete provider account or remote quota APIs, automatic hooks, attention queue, permission relay or voice control. Cursor CLI and Grok Build run in visible terminals. Grok Build has a manual sign-in check and experimental inbox delivery via a temporary agent definition. The terminal-scoped MCP inbox does not follow conversation changes. Claude development channels can request a turn with explicit opt-in. The 0.2.3 Windows 11 run confirmed Claude pickup. Signed-in Grok MCP still requires verification. Recheck other builds. No agent board tools, Codex turn queue or Antigravity MCP integration on Windows. Verify each installed CLI and version separately |
| Meetings | Local library, notes, explicit microphone and optional system recording, pause, offline speech recognition, per-track names, Markdown export and reviewed meeting questions | Device selection and synthetic review are implemented. Verify audio devices, loopback, Windows speech packs and CLI versions. No automatic meeting detection, automatic summaries, full diarization or downloaded macOS speech engines |
| System integration | Windows media session controls and portable build workflow | No WidgetKit, Dynamic Island, Sparkle, Windows installer, code signature, automatic updates or complete companion features |

## Test candidate limits

Use the [agent checks](AGENTS-TESTS.md) for the supported history and usage subsets. The Windows build uses the existing ring provider for rustls. It lacks hybrid post-quantum key exchange. AccessKit exposes application controls, but the native UI Automation tree, Narrator output and terminal text reading need checks. The agent message transport uses a random per-launch credential on loopback. It does not protect against a malicious process running with the same user rights.

The x64 ZIP is unsigned. There is no installer or update service. Use the separate-folder procedure in README.md. Process and memory measurements under Wine cannot establish Windows budgets.

## Windows 11 VM handoff

Use the existing guest and a local test account. Keep the original executable, user projects and the VM intact. Copy the new ZIP through a share that you already trust. Extract the ZIP to a fresh local directory in the guest. Check the executable hash. If the guest is Windows on Arm, record whether the x64 emulator is active.

Run the bundled WindowsSmoke.ps1 in the foreground as described in README.md. It uses an isolated folder and checks two shell commands. Keep the JSON report with the build. Test these additional steps separately.

1. Open the test folder from the report. Select desktop.ini. Confirm that the text is readable. Save an edit and reopen the file. Verify UTF-16 encoding.
2. Create a terminal with the visible button. Run `echo %CD%`. Confirm the test folder. Open its tab, split right and down, resize each pane and run a different command in each. Confirm that switching views preserves the same sessions.
3. Add a note, a file and an image. Link cards. Move, pan and zoom. Save, close and reopen. Confirm that no process or previous command starts on restore.
4. Test a Markdown edit and a split pane. Save the focused pane. Use project search to preview a replacement. Verify that disk content stays unchanged until save.
5. In a disposable local Git repository, inspect changes, stage a hunk and review the staged diff. Keep all remote, publish and provider actions disabled unless separately authorized.
6. Under AI providers, inspect a connection-test preview. Confirm the URL, model and token budget. The preview must contain no project text. A live test requires an approved endpoint and permission to spend quota. Never copy API keys or meeting text into logs.
7. Check optional microphone, speech, media and agent operations only with the required devices, software and permission. Record skipped checks explicitly.
8. Record Windows version, graphics adapter, DPI, CPU type, startup time, idle working set, peak memory and memory after closing panes. Repeat after fixing each failure.

Keep Wine results separate from Windows results. Wine 10 requires an explicit console-device redirect for its built-in Command Prompt. The application uses the standard Windows pseudo console path on Windows.
