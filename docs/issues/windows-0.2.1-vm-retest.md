# Rafu 0.2.1 · Windows 11 regression rerun

See the [0.2.2 fixes and test evidence](windows-0.2.2-qa.md) for the next build. The results below apply to the earlier version.

**Keep 0.2.1 in testing. The live Claude round trip passed. Three failures reproduced and the clean-install dependency remains open. Of 21 findings, 13 passed, 3 were partial and Cursor remained blocked.**

30 December 2026 · VMPal Windows 11 Pro ARM64 build 26100 · Windows x64 portable app · 200% scaling · isolated app data and synthetic projects.

The portable 0.2.1 executable was created on the VM at 9:23:46 PM IST on December 30, 2026. The last cloud message linked the same artifact. The ZIP and executable hashes matched. No replacement was installed during the 10:11–10:26 PM IST rerun. The previous 0.2.0 folder remains separate.

[Windows artifact](https://github.com/ameetdeshpande/rafu/actions/runs/52784390688/artifacts/18256150867) · [Run](https://github.com/ameetdeshpande/rafu/actions/runs/52784390688) · [Source](https://github.com/ameetdeshpande/rafu/commit/2a90ea81d8169a1122c5dd77f42a48a0466e94a3) · [Previous run](https://github.com/ameetdeshpande/rafu/blob/windows/docs/issues/windows-0.2.1-vm-regression.md)

- ZIP SHA-256 `672a65ab97c6394f5a2cd4d22a554e5c75448859b7fd8990aff7be581ef0562e`
- EXE SHA-256 `8aaea344287cb6a78c6d09b036cd0a169bcd08b8c345baf2138ed9ae93f80d74`

## Open failures

### WIN-19 · P1 · First launch requires the Visual C++ runtime

The first install failed before showing the UI. Installing Microsoft.VCRedist.2015+.x64 14.52.37029.0 restored launch. The ZIP contains no VCRUNTIME140.dll and the executable still imports it. This rerun kept the runtime in place.

**Acceptance** — Verify the delivered package on clean x64 and ARM64 Windows 11 images. Bundle what is required or guide users through a verified prerequisite before first launch. Report loader failures clearly.

### WIN-15 · P2 · The smoke test can type into an internal window

PowerShell 5.1 passed once in two cold starts. Both PowerShell 7.7.1 attempts failed. The main handle and foreground handle matched on those failures, but the window class was Winit Thread Event Target with an empty title. A separate 7.7.1 diagnostic checked the foreground process and visible title without process-ID activation. It passed both markers.

**Acceptance** — Require both correct marker files on repeated cold starts in both shells. Confirm the intended visible window before every input and abort on focus loss.

### WIN-20 · P2 · Selecting terminal 14 leaves it unreadable

Start eight cards. Create six more via Ctrl+T without leaving the terminal group. With the sidebar open, choose Terminal 14 in Terminals. Group 9 becomes active but the last panes are thin strips. Commands intended to create group14.txt and second14.txt produced neither file. A comparable command in standalone Terminal 19 wrote tab19.txt. The destination of the missing keystrokes is unknown.

**Acceptance** — Bring each selected pane, label, prompt and cursor into view. Verify marker delivery only to the selected pane at multiple widths and 200% display scaling.

### WIN-21 · P2 · Two different files look identical

Open 工.txt and 作.txt in one folder. Both appear as □.txt in Files and the tab strip. Windows returned decimal code points 24037 and 20316. Each file opened with its own correct contents, leaving a risk of editing the wrong file.

**Acceptance** — Verify distinct glyphs in Files, tabs, title, search, terminal output and file actions. Confirm saving updates only the selected file.

## Regression results

| ID | Result | Area | Guest evidence |
| --- | --- | --- | --- |
| WIN-01 | Pass | Claude messaging | Two signed-in Claude Code roles exchanged a request and a reply over Rafu MCP using Allow. The retry returned the same ID. Both records showed Delivered. The tester prompted each inbox check. |
| WIN-02 | Pass | Gemini | Rafu resolved Gemini CLI 0.74.1 through ARM64 Node and opened the expected folder trust screen. |
| WIN-03 | Blocked | Cursor | The launcher explains the missing verified Windows executable and disables launch. No working Cursor agent was available. |
| WIN-04 | Partial | Working folders | Cline and Kimi showed the correct spaced local folder. CMD and PowerShell wrote verified files there. Agent trust screens were left untouched. Network shares remain untested. |
| WIN-05 | Pass | Restore roles | Both saved roles returned stopped with Fresh agent and Start shell. Ask returned on restart and no live messages carried over. |
| WIN-06 | Pass | Rename | An empty name triggered validation. Enter saved Live QA. Escape cancelled the next edit and the name persisted across restart. |
| WIN-07 | Pass | Fit all | All 14 cards fit with the sidebar open at full and reduced height. The 20-card board also fit and selecting a saved chart zoomed to it. |
| WIN-08 | Pass | CLI discovery | Native Codex and Cline were detected. Both Codex and Claude reached the request preview from Meetings. |
| WIN-09 | Pass | Tab overflow | Terminal 20 was visible when selected. Ctrl+Shift+Tab reached 19, where a typed command wrote the expected marker. |
| WIN-10 | Partial | Accessibility | UI Automation returned 36 controls for Terminals, 47 for Agents, 81 for the board, 46 for Search and 47 for Meetings. Full Narrator speech and traversal remain untested. |
| WIN-11 | Partial | OpenCode | Two private instances had two processes each. Closing the first removed its pair. Closing the window removed the remainder. Shared-service ownership remains unverified. |
| WIN-12 | Pass | Replace | Two matches in two files became unsaved tabs. Disk contents stayed unchanged until Save. A new search returned zero matches for the old string. |
| WIN-13 | Pass | Git | Missing Git and a non-repository produced distinct instructions. The staged preview and disposable local commit included only line 2. Line 30 stayed unstaged. |
| WIN-14 | Pass | Meetings | The question and notes selection were required. Codex and Claude showed the expected question and note. Both were cancelled. Markdown export matched. |
| WIN-15 | Fail | Foreground smoke | All eight executable path checks resolved. The packaged test timed out at the first marker on both PowerShell versions during this run. See the cold starts below. |
| WIN-16 | Pass | Usage | Rafu matched an independent sum by assistant message ID both before and after the exchange. Six sessions showed 1,190,703 tokens and eight showed 1,743,686. |
| WIN-17 | Pass | Resume | History restored the latest Reviewer exchange to the stopped Reviewer card with the prior reply intact. The board still had two cards. |
| WIN-18 | Pass | Time labels | The History and Usage screens displayed UTC timestamps and identified UTC in the filter. |
| WIN-19 | Open | Runtime dependency | The original clean launch failed without VCRUNTIME140.dll. The same EXE still imports that DLL. The runtime stayed installed. The clean-image failure was carried forward. |
| WIN-20 | Fail | Grouped terminals | Selecting Terminal 14 opened Group 9 with the rightmost panes collapsed. Neither of two keyboard attempts created a marker. Standalone Terminal 19 succeeded. |
| WIN-21 | Fail | Unicode filenames | Files and editor tabs rendered 工.txt and 作.txt identically as □.txt. Opening them showed distinct contents for U+5DE5 and U+4F5C. |

## PowerShell cold starts

| Start UTC | PowerShell | Script | Window | Input idle | Markers |
| --- | --- | --- | --- | --- | --- |
| 16:51:58 | 5.1.26100.4202 | Packaged | Untitled handle | 121 ms | First marker failed |
| 16:52:42 | 7.7.1 | Packaged | Winit Thread Event Target | 111 ms | First marker failed |
| 16:53:33 | 5.1.26100.4202 | Packaged | Visible Rafu window | 94 ms | Both passed |
| 16:54:19 | 7.7.1 | Packaged | Winit Thread Event Target | 101 ms | First marker failed |
| 16:55:04 | 7.7.1 | Diagnostic | Visible window check | 116 ms | Both passed |

The diagnostic is separate from the shipped pass rate.

## Additional evidence and scope

### Claude exchange

With Allow active for this disposable pair, Builder #2 sent ELM-603 twice with retry key elm603. Both calls returned message 3. Reviewer #1 received and acknowledged it, then sent ELM-603 QA-847 as message 4 linked to 3. Builder read and acknowledged the exact reply. Both displayed Delivered. Neither receive prompt supplied the expected code. Each inbox check was prompted, so automatic wake-up remains unverified.

### Session state

Disconnect and reconnect worked. Both roles exited. Restart restored the board name, stopped cards and Ask. History resumed Reviewer on the same card with its earlier reply. The test did not change the default approval mode for other workspaces.

### Token accounting

The six original totals were 560,727, 77,959, 197,078, 198,206, 38,996 and 117,737. The fresh sessions added 355,590 and 197,393. The independent calculation counted the final usage per assistant message ID, including input, cache write, cache read and output. These are local usage records.

### Windows tools

Version probes returned Codex 0.180.0, Claude Code 2.1.356, Cline 3.0.77, OpenCode 2.7.0, Kimi 2.11.1, Gemini 0.74.1 and Antigravity CLI 1.6.6. Only Claude completed a live agent exchange. All eight path checks passed across PowerShell 5.1 and 7.7.1 using bare, relative, absolute and explicit paths. RemoteSigned applied only to the test processes.

### Terminal load and memory

A full pane and a shorter split reached DONE-5000 and returned to a prompt. Three panes wrote three distinct verified markers. The passing packaged run recorded 124.3 MiB initially and 130.0 MiB with two terminals. The 20-card app process used 229.1 MiB at one sample, excluding child processes. These observations are specific to the VM.

### Data integrity

UTF-16LE BOM, Ω and CRLF survived editing. A save conflict left the external update intact. Two-file Replace and the local Git hunk commit were independently verified on disk. The commit used only the disposable repository.

### Canvas and meetings

A copy of the earlier canvas showed saved terminal cards, notes, a visual link, an image, whiteboard strokes, a diagram and the chart. Malformed JSON blocked Apply. The original canvas hash remained unchanged. The meeting note exported correctly. Audio capture, sending meeting requests, full Narrator traversal, network shares and complete macOS parity remain unverified.
