# Rafu 0.2.1 Windows 11 regression

**Decision — keep in testing.** 13 passed the reported scenario, 3 had partial coverage, 4 failed and 1 remains blocked. This covers the [original 15 findings](windows-0.2.0-qa.md), [three signed-in Claude findings](windows-claude-qa.md) and three new regressions or gaps. The [builder’s verification](windows-0.2.1-qa.md) covers automated tests separately.

## Tested package

30 December 2026 · Windows 11 Pro ARM64 build 26100 · x64 app in VMPal · isolated local application data, synthetic files, disposable Git repository and signed-in Claude Code 2.1.356. The original 0.2.0 app and canvas remained separate.

- [Windows build 52784390688](https://github.com/ameetdeshpande/rafu/actions/runs/52784390688) · 115 tests passed on the runner. [Source 2a90ea81](https://github.com/ameetdeshpande/rafu/commit/2a90ea81d8169a1122c5dd77f42a48a0466e94a3).
- ZIP SHA-256 `672a65ab97c6394f5a2cd4d22a554e5c75448859b7fd8990aff7be581ef0562e`
- EXE SHA-256 `8aaea344287cb6a78c6d09b036cd0a169bcd08b8c345baf2138ed9ae93f80d74`
- Both hashes matched in the guest. The executable is unsigned.

## Failures to fix

### WIN-19 · P1 · The portable package cannot start without the Visual C++ runtime

Extract the Windows runner ZIP on a Windows 11 ARM64 guest with no Microsoft Visual C++ x64 Redistributable. Starting Rafu fails before the UI loads. Windows reports a missing VCRUNTIME140.dll. Installing Microsoft.VCRedist.2015+.x64 14.52.37029.0 via WinGet unblocked the same executable.

**Acceptance** — Test on a clean Windows 11 image. Make the portable build self-contained or provide a documented and verified prerequisite path before the first launch. Verify x64 and ARM64 with emulation. An unattended smoke run should report loader failures directly.

### WIN-15 · P2 · PowerShell foreground testing can select an internal window

All eight path-only checks succeeded, covering bare filename, relative, absolute and explicit executable paths in both PowerShell versions. The first 5.1 foreground run failed. A second run passed both markers. Three 7.7.1 runs failed at the first marker. Keep the smoke app and console visible. In this guest the default policy is Restricted, so the test processes used RemoteSigned without changing the machine policy.

During a failure, Windows exposed two windows for the same process. MainWindowHandle pointed to an untitled 26 × 26 Winit Thread Event Target. The visible titled window was 2,526 × 1,191. The normal script reached input idle but no first terminal appeared. A separate PowerShell 7 diagnostic removed process-ID activation and verified the actual foreground owner PID and visible Rafu title before each input. Both terminal files passed. The shipped script still fails intermittently.

**Acceptance** — Verify the intended visible window on repeated cold starts and avoid focusing an internal event target. Retain the per-input focus guard. On focus loss, abort before sending more keys. Require both correct marker files on PowerShell 5.1 and 7.

### WIN-20 · P2 · A selected terminal inside a group is unreadable

Create eight independent cards. On the canvas press Ctrl+T, then repeat while the terminal tab is active until there are six panes in that group. Keep the sidebar open. Select Terminal 14 from Terminals. The Group 9 tab becomes visible, but the last panes collapse into narrow strips. Contrast with selecting a standalone Terminal 20, which is completely visible.

**Acceptance** — Bring the selected pane, its label, prompt and cursor into view and provide a way to reach every sibling at high DPI. Confirm typing reaches only the selected terminal. Repeat with six and ten panes at multiple widths.

### WIN-21 · P2 · Distinct Unicode filenames display identically

Open the synthetic folder `Rafu QA Ω 工作`. Create distinct `工.txt` and `作.txt` files. Both display as `□.txt` in the explorer and tabs. The folder title and terminal also lose the Chinese characters. Independent reads verified the distinct code points and a relative marker landed in the correct directory.

**Acceptance** — Show distinguishable, correct names in the explorer, editor tabs, title, search, terminal and file actions. Verify the selected file and the destination before editing or saving. Check fallback rendering on a clean guest.

## Signed-in message evidence

Start Builder and Reviewer from the saved lineup with live links enabled. Both registered, with IDs 2 and 1 respectively. Explicitly connect them. In Ask, the user approved message 3. It expired before the receiver collected it, and the app showed Failed without explaining why. The user enabled Allow for this disposable pair.

Builder sent MAPLE-891 twice with the same retry key. Both sends returned ID 4. Reviewer was prompted to receive and acknowledge without seeing the token in its prompt. It echoed the token and added CEDAR-274 in reply 5, linked to 4. Builder independently retrieved the exact text and acknowledged it. Both records showed Delivered. The tester prompted each inbox check. This verifies native MCP exchange with explicit pickup. It does not establish automatic agent wake-up. Disconnect and reconnect worked. Restart restored Ask, stopped roles and no pending messages. Off and denial were exercised only by the builder's synthetic tests.

## Regression matrix

| ID | Result | Guest observation |
| --- | --- | --- |
| WIN-01 | Pass | Live Claude round trip. An approved message expired before pickup. A fresh request and linked reply were both acknowledged. Same-key retries created one message. |
| WIN-02 | Pass | Gemini CLI 0.74.1 was discovered via ARM64 Node and reached folder trust directly from Agents. |
| WIN-03 | Blocked | Cursor now explains that no native Windows executable has been verified and disables launch. No live Cursor test. |
| WIN-04 | Partial | Cline and Kimi displayed the right local folder without UNC warnings. CMD and PowerShell wrote to the right spaced path. CMD also passed in a Unicode path. No agent trust bypass or network-share test. |
| WIN-05 | Pass | Reopened two saved Claude roles without running processes. Both offered Fresh agent and Start shell. Approvals and sessions stayed disconnected. |
| WIN-06 | Pass | Enter persisted QA pair across relaunch. Escape cancelled an edit. Empty and duplicate names showed validation. The saved lineup remained separate. |
| WIN-07 | Pass | Fit all exposed every card on a short 14-card board with the sidebar on and off. A 20-card overview also fit. Selecting a card zoomed to it. |
| WIN-08 | Pass | Fresh settings detected native ARM64 Codex and Cline. Both Codex and Claude reached meeting review. No credentials or requests were sent from Meetings. |
| WIN-09 | Pass | Terminal 20 scrolled fully into view and Ctrl+Shift+Tab selected 19. Named roles appeared. Grouped panes have a separate defect below. |
| WIN-10 | Partial | UI Automation returned 42–58 controls per tested view, including the approval buttons. Keyboard shortcuts worked. Full Narrator speech and traversal remain unverified. |
| WIN-11 | Partial | Two private OpenCode instances were isolated. Closing one removed only its two processes. Closing the window removed the rest. Default shared-service ownership was not retested. |
| WIN-12 | Pass | Two-file replacement cleared stale results immediately, kept changes unsaved until Save and returned zero old matches after saving. |
| WIN-13 | Pass | Ctrl+5 opened Agents. Distinct messages appeared for missing Git and a non-repo folder. A local repository supported a single-hunk commit. |
| WIN-14 | Pass | Visible note controls and required-input guidance on dark and light themes. Codex and Claude previews matched the synthetic text. Cancel and Markdown export passed. |
| WIN-15 | Fail | All eight path checks passed. Packaged foreground runs passed 1 of 2 on PowerShell 5.1 and 0 of 3 on 7.7.1. A separate visible-window diagnostic passed both markers on 7.7.1. |
| WIN-16 | Pass | Rereading the original four Claude sessions produced 432,898 tokens after refresh. All four individual totals match. |
| WIN-17 | Pass | Selected the stopped Reviewer role in History. The earlier conversation reopened on card 2 with its prior answer of 68. No third card or automatic live route. |
| WIN-18 | Pass | History and Usage now label times and date filtering as UTC. |
| WIN-19 | Fail | New · The Windows runner ZIP failed at first launch without VCRUNTIME140.dll. Installing the Microsoft x64 runtime unblocked the app. |
| WIN-20 | Fail | New · Six successive terminals in Group 9 compressed the last panes to slivers. Selecting Terminal 14 did not reveal a readable pane. |
| WIN-21 | Fail | New · 工.txt and 作.txt displayed identically as □.txt in Files and tabs. The title and terminal also lost Chinese glyphs. File paths were correct. |

## Other baseline checks

- Main and short CMD panes both showed DONE-5000 and the prompt. Three split panes wrote three verified markers. PowerShell also wrote a marker in the intended workspace.
- Previously saved notes, image, visual link, stopped cards, whiteboard strokes, diagram and generated chart were visible. Malformed JSON blocked Apply. The original canvas hash was unchanged.
- UTF-16LE BOM, omega and CRLF survived editing. A conflict did not overwrite an external edit. The staged preview and local commit contained only the selected hunk, leaving the other edit unstaged.
- Native meeting previews included only the synthetic note and question. Both previews were cancelled. Markdown export matched. The provider preview contained no project content. Audio, live meeting requests, physical display changes and full Narrator testing were outside the verified coverage.
- The UI Automation probe returned 48 controls for Board, 58 for Agents, 42 for approvals, 57 for Editor, 42 for Search, 55 for the provider dialog and 47 for Meetings. The approval controls were individually named.
