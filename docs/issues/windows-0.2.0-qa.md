# Windows 0.2.0 QA register

See the [0.2.2 fixes and test evidence](windows-0.2.2-qa.md) for the next build. The results below apply to the earlier version.

**Decision** — Local workspace testing can continue. Live multi-agent work needs further validation before a parity release.

Tested on 30 December 2026. The target branch is `windows`. The cloud build came from [the Windows 0.2.0 source](https://github.com/ameetdeshpande/rafu/commit/73bc4bb63be88337baefda03002634a8c58075dd). The installed x64 executable matched the versioned download. Its SHA-256 was `3c3eb4224f2a5fde728bfdcbdcf0ccf707499079529be8e900fcb3930df2b169`.

The test used Windows 11 Pro build 26100 on ARM64, x64 emulation, 16 GiB RAM, VMPal 0.159 and a 192 DPI application window. The desktop was 3024 × 1678. Tests used a disposable local repository. No live paid inference, account authentication or audio capture was tested.

## How to track progress

Keep the original observation. For each item, add the change commit, tests, platform, result and remaining limitation. Use **Open**, **Changed, awaiting Windows retest**, **Verified**, or **Blocked**. Give the dependency and next check for each blocked item. A missing third-party tool or a VM limitation is not proof of an application defect.

P1 affects the release claim or the safe location of work. P2 affects routine use or needs investigation before wider rollout. P3 affects clarity or test reliability. The register started with 15 open findings. The [0.2.1 test report](windows-0.2.1-qa.md) gives the source revisions, test logs, results and remaining Windows 11 checks for each item. The [Claude follow-up](windows-claude-qa.md) adds usage, resume and timezone checks.

| ID | Priority | Finding | Classification | Status |
| --- | --- | --- | --- | --- |
| WIN-01 | P1 | Live links and approval flow | Capability gap | Changed, awaiting Windows retest |
| WIN-02 | P1 | Gemini CLI detection | Defect | Changed, awaiting Windows retest |
| WIN-03 | P1 | Cursor Agent setup | Dependency gap | Blocked |
| WIN-04 | P1 | Agent working directory | Investigation | Changed, awaiting Windows retest |
| WIN-05 | P2 | Agent identity after restore | Restore gap | Changed, awaiting Windows retest |
| WIN-06 | P2 | Rename an Ensemble | Defect | Changed, awaiting Windows retest |
| WIN-07 | P2 | Fit all in a short window | Layout defect | Changed, awaiting Windows retest |
| WIN-08 | P2 | CLI and meeting readiness | Integration gap | Changed, awaiting Windows retest |
| WIN-09 | P2 | Active terminal tab visibility | Navigation defect | Changed, awaiting Windows retest |
| WIN-10 | P2 | Windows accessibility | Investigation | Changed, awaiting Windows retest |
| WIN-11 | P2 | OpenCode process lifecycle | Investigation | Changed, awaiting Windows retest |
| WIN-12 | P3 | Stale project search results | Defect | Changed, awaiting Windows retest |
| WIN-13 | P3 | Launcher shortcut and Git setup | Usability defect | Changed, awaiting Windows retest |
| WIN-14 | P3 | Meeting question and selection controls | Usability defect | Changed, awaiting Windows retest |
| WIN-15 | P3 | PowerShell smoke test invocation | Test tooling defect | Changed, awaiting Windows retest |

## Reproduction and acceptance criteria

### Live links and approval flow (WIN-01)

**Observed** — Save a lineup with a Codex Builder and a Claude Code Reviewer. Select Start all. Both start. The board has zero links. Add a link between the cards. The Windows link is visual only. Independent launch is valid. A user cannot send work through a live link.

**Acceptance** — Keep launch and linking separate. Let the user explicitly connect the two visible terminals. Prove a request and reply with distinct sender, recipient and message IDs. Show pending, denied, delivered and failed states. Test Off, Ask (default) and Allow, timeouts, duplicate retries, disconnection and reconnection. A denied request must have no effect. Acceptance alone must never imply the other agent read a message. Keep changes visible, scoped to the Ensemble and reversible where possible.

### Gemini CLI detection (WIN-02)

**Observed** — Install @google/gemini-cli 0.74.1 globally with npm. Restart Rafu. Agents shows Executable unavailable. Apply the full path to gemini.cmd outside the workspace. Rafu rejects it. In a Rafu Command Prompt, gemini --version returns 0.74.1 and gemini reaches the folder trust screen.

**Acceptance** — Find the supported installation safely. Check version and start from Agents after a clean install, refresh and relaunch. Give a precise reason for any rejected location. Keep protection against project-local executable substitution. Check paths with spaces.

### Cursor Agent setup (WIN-03)

**Observed** — Open the Cursor installation guide from Agents. The configured page led to Grok Build. The installer reviewed supported Linux and macOS. WinGet returned no cursor-agent match. Rafu expected cursor-agent.exe. No supported native binary was verified.

**Acceptance** — Verify the current official Windows route, supported architectures and command identity. If supported, demonstrate install, version and interactive launch. Otherwise identify the entry as unsupported with accurate guidance, disable invalid actions and record the dependency. Never silently substitute another tool or mark it tested.

### Agent working directory (WIN-04)

**Observed** — Open a local folder with spaces. Start native Cline 3.0.77. Two CMD messages say the UNC path is unsupported and Windows is the fallback directory. The trust prompt names the intended folder. Kimi 2.11.1 also shows an extended path. Ordinary CMD and PowerShell used the right folder. No wrong-folder write was observed.

**Acceptance** — Trace the parent and child working directories for each launcher. Verify a harmless relative marker in an isolated folder, including spaces and Unicode. Check drive paths, extended local paths and genuine network shares separately. If a location cannot work, stop with guidance before any command runs elsewhere. Preserve the trust prompt.

### Agent identity after restore (WIN-05)

**Observed** — Launch the named pair. Close Rafu, reopen the workspace from Recent and inspect Terminals. The two agent rows now read Command Prompt. Start shell on the former Builder opens plain CMD. The saved lineup still has both roles.

**Acceptance** — Keep the label, role, agent, selected profile reference and layout on each stopped card. Offer explicit actions for a fresh agent or a regular shell. A restored workspace must never run a prior command, replay a prompt, resume a process, restore credentials or send a message by itself.

### Rename an Ensemble (WIN-06)

**Observed** — Open the active Ensemble menu and click its rename field. The popup closes before typing. Enter a new name and open the menu again. The previous name remains. Repeated after relaunch.

**Acceptance** — Keep pointer and keyboard focus in the field. Enter saves, Escape cancels. Handle empty and duplicate names clearly. Verify the new name in the selector and after reopen. Renaming a board must leave saved agent lineups intact.

### Fit all in a short window (WIN-07)

**Observed** — Use a board with 14 cards, including terminals, a diagram, a whiteboard and a generated view. Snap the window to the upper part of the display. Fit all stops at 25 percent and clips both outer rows. Maximizing helps.

**Acceptance** — Show all card bounds inside the usable board, or give a complete navigable overview when a readable scale cannot fit. Keep card controls reachable. Repeat with the sidebar on and off, across different window sizes and scale factors.

### CLI and meeting readiness (WIN-08)

**Observed** — Install cline 3.0.77 and @openai/codex 0.180.0 globally with npm. Cline needs a manual path to its packaged native executable. Codex opens via Node, but Meetings rejects it until the native executable is selected. The manual paths survive restart.

**Acceptance** — Discover compatible native binaries for the actual architecture and show separate terminal and meeting readiness. Verify automatic detection, explicit override, refresh, upgrade, missing files and fallback. Never weaken the native-only requirement for private meeting text. Check both Codex and Claude previews with synthetic notes.

### Active terminal tab visibility (WIN-09)

**Observed** — With the sidebar open, select Terminal 14 from Terminals. Its Reviewer pane opens. Only the edge of the active tab is visible after Terminal 13. Generic numbers obscure the agent and role.

**Acceptance** — Reveal the active tab for clicks, keyboard navigation, direct selection and restore. Show its role and agent when available. Test overflow and close behavior with at least 14 cards and duplicate agent types.

### Windows accessibility (WIN-10)

**Observed** — On the focused app, the VM accessibility tree returned the system menu and three title bar controls only. Some keyboard shortcuts worked. The VM observation alone cannot establish what a screen reader can access.

**Acceptance** — Test with Windows UI Automation and Narrator. Verify meaningful names, roles, states, focus order, visible focus, keyboard-only operation and announcements for the editor, search, tabs, board, agents, approvals, dialogs and meetings. Include a native accessibility tree or equivalent evidence.

### OpenCode process lifecycle (WIN-11)

**Observed** — Launch OpenCode 2.7.0 in a visible terminal. Close the test window with running terminals and confirm. The frontend exited. Its opencode serve --service child remained for more than a minute at about 320 MiB in one sample. Shared service ownership was not established.

**Acceptance** — Determine ownership before shutdown. Test close pane, close window, normal exit and multiple clients. Stop owned work within a documented bound. Preserve shared and unrelated services. Explain any intentional service lifetime and safe stop option. Record process trees and memory before and after.

### Stale project search results (WIN-12)

**Observed** — Search for Alpha in two files. Preview Alpha to Bravo, apply to both tabs, then save. The editor, Markdown preview and files show Bravo. The results pane still shows Alpha.

**Acceptance** — Keep the preview and unsaved-buffer behavior. Recompute or explicitly invalidate results, counts, positions and previews on apply, save, undo, redo or external change. An old row must never silently apply a replacement to stale content.

### Launcher shortcut and Git setup (WIN-13)

**Observed** — In a fresh workspace Ctrl+5 opened Ensembles instead of the documented agent launcher. With Git absent, the Git page asked the user to open a workspace even though a folder was open.

**Acceptance** — Make the launcher shortcut and help agree. Distinguish no folder, missing Git, folder outside a repository and command failure. Show the correct recovery for each and test refresh after setup.

### Meeting question and selection controls (WIN-14)

**Observed** — On Indigo, unchecked note and transcript options look like plain text. The example question resembles entered text. Review gives an empty-question or missing-text error only after a click.

**Acceptance** — Show visible empty and selected states, a clear example and the required inputs. Make incomplete requests visibly unavailable with a reason. Verify keyboard control, light and dark themes, the exact data preview, cancellation and explicit send. Keep audio out of the text request.

### PowerShell smoke test invocation (WIN-15)

**Observed** — In the extracted directory run powershell.exe -NoProfile -File WindowsSmoke.ps1. The default executable path failed in Join-Path because the script root was empty. In interactive Windows PowerShell, .\\WindowsSmoke.ps1 passed both markers.

**Acceptance** — Support bare filename, relative and absolute paths, a different starting directory and an explicit executable path with spaces. Test on Windows PowerShell 5.1 and PowerShell 7. Keep the focus check and isolated temporary folder. Stop on focus loss. Record a useful failure and nonzero exit. Label a syntax check separately from a foreground run.

## Remaining parity and test coverage

Track these separately from the 15 observations. Compare [the Windows coverage document](../../windows/PARITY.md), [the Windows guide](../../windows/README.md), the repository agent guide and current macOS behavior. Some items are known product differences. Others need more test evidence. Record the result for each feature.

- [ ] **Workspaces and editor** — Verify linked roots, cross-folder search, detached tabs, undo history, file changes outside Rafu, recoverable deletion, conflicts, formatting, Markdown and MDX, syntax and symbol coverage, IME, multiple cursors, regex and opt-in language servers. Keep writes explicit and check encoding and line endings.
- [ ] **Ensemble tools and views** — Compare the macOS board actions, layout, undo, file compatibility, live browser, interactive generated views, remote images, streamed updates and agent controls. Protect local files, isolate workspaces and require user control of external content. Test malformed and oversized inputs.
- [ ] **Terminals and source control** — Check special keys, ANSI output, resizing, clipboard, long-running jobs, bounded scrollback, parked panes and safe restoration. Test staging and unstaging hunks, review, blame, branches, conflicts, stashes, worktrees, signing and remote operations with disposable repositories. Do not publish a test repository.
- [ ] **Agent and provider workflows** — Check the full supported roster, profiles, models, hooks, attention, approvals, agent history, local usage, remote quotas, voice control and live messaging. History exposed three providers and Usage four for eight launcher entries. Explain each supported subset. Check credential storage policies, provider streaming, cancellation and failure recovery. Keep local counts separate from account limits.
- [ ] **Meeting workflows** — Check device choice, microphone and system tracks, pause, speech recognition, speaker names, diarization, detection, summaries, review, Markdown export and permission-controlled agent access. Use synthetic inputs. No private meeting data, audio capture or live provider calls without explicit consent.
- [ ] **Desktop and delivery** — Check mixed DPI, keyboard access, font settings, media controls, companion workflows, startup, memory, Windows packaging, signatures, updates and rollback. Compare outcomes for platform-specific Mac features. Record unavailable equivalents and external signing or service dependencies explicitly.

## Regression baseline

- Both interactive smoke markers passed. One run reached input idle in 436 ms. The working set went from 131.6 to 136 MiB. These are reference measurements from one guest.
- Explorer launch, CMD and PowerShell worked. The first direct VMPal command launch routed shell output outside the card. Reproduce that launch separately from the normal desktop path.
- Three panes ran independent commands. The 5,000-line test returned to a prompt. Restored shells stayed stopped.
- Board cards, note, image, visual link, whiteboard strokes, diagram, JSON view, split layout and separate named lineup survived restore. Invalid JSON blocked Apply.
- UTF-16LE BOM, omega and CRLF survived editing. Replacement stayed in buffers until save. A stale save could not overwrite an external edit.
- Local Git committed only the selected hunk. Another change stayed unstaged. The staged AI draft showed only the selected patch. The provider connection preview omitted project text.
- Synthetic meeting notes exported to Markdown. Native Codex and Claude reached request review. No request was sent.
- Seven of eight listed CLIs returned a version. Six opened an interactive screen from Agents. Gemini worked in a regular terminal. Cursor remained unavailable. A welcome or trust screen only verifies launch.
- Version checks used Codex 0.180.0, Claude Code 2.1.356, OpenCode 2.7.0, Cline 3.0.77, Kimi Code 2.11.1, Gemini CLI 0.74.1 and Antigravity 1.6.6. Supporting tools were Git 2.56.1.windows.2, GitHub CLI 2.108.0, Node.js 26.15.1 and npm 11.21.3.
