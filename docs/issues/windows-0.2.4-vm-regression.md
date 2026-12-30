# Rafu 0.2.4 · Windows 11 regression

**21 of 30 checks passed. Claude woke automatically in both directions. Grok still cannot register with Rafu. Six checks remain partial, one is blocked and two failed.**

31 December 2026 · Windows 11 ARM64 build 26100 in VMPal · 9 virtual CPUs · 16 GiB configured · 192 DPI · x64 portable app

I installed the published prerelease side by side at 12:39:25 AM IST on 31 December 2026. The ZIP and executable matched the published SHA-256 digests. The 12:26 AM preview had the same version number but a different source commit, d7b4f4fa. That preview exited on Grok startup with MCP. Grok starts on the published revision, but its messaging connection remains unavailable.

[Package](https://github.com/ameetdeshpande/rafu/releases/tag/windows-v0.2.4) · [Runner](https://github.com/ameetdeshpande/rafu/actions/runs/52819058274) · [Source](https://github.com/ameetdeshpande/rafu/commit/ca1fbeb7176f563a59ef5b501d4f2d8faad7ae04) · [0.2.3 baseline](https://github.com/ameetdeshpande/rafu/blob/windows/docs/issues/windows-0.2.3-vm-regression.md)

## Development exercise

Claude added literal title search to Pocket Ledger. In Grok, GPT-6.2 Sol reviewed the result and identified a long-query overflow. I reproduced it on the VM and had Claude read the review. The reviewer then repeated the check and confirmed the fix in GUIDE.md.

The final app passed 34 Edge checks, eight targeted checks and seven fresh supplementary checks. Title, month and category filters intersect correctly. December spending of ₹2,110.80 still leaves ₹889.20 against a ₹3,000 budget regardless of search text. A 120-character query widened the 390-pixel page to 971 pixels before the fix. It now wraps within 390 pixels.

## WIN-22 · Automatic wake passed on the published 0.2.4 build

On 31 December at 1:04 AM IST, the user confirmed Claude’s development channel in both terminals. With Allow and the QA review link active, I typed one prompt into Builder. Reviewer woke for PLUM-824, acknowledged message 3 and replied with a fresh code, KIWI-317. Builder had ended its first turn. It woke for reply 4, acknowledged it and printed the code. Neither agent needed a manual inbox check.

| Elapsed | Agent | Event |
| --- | --- | --- |
| 0.00 s | Builder | Only typed prompt |
| 7.40 s | Reviewer | Channel wake for message 3 |
| 9.76 s | Builder | Initial turn ended |
| 13.52 s | Reviewer | Acknowledged message 3 |
| 18.96 s | Builder | Channel wake for reply 4 |
| 23.20 s | Builder | Acknowledged reply 4 |
| 25.54 s | Builder | Printed KIWI-317 |

Both messages showed Delivered. The 23.20 seconds from prompt to final acknowledgment include model work. This is one round trip, not a latency benchmark. Claude still printed a startup warning about server:rafu. The recorded channel events and receipts confirm that the link worked in this session. Grok registration remains a separate blocker.

## Separate inbox-only comparison

In the isolated Live arrows Ensemble, I enabled Allow and connected two signed-in Claude Code sessions with inbox-only pickup. Builder sent the same retry key twice. Reviewer received a single message, acknowledged it and replied TEAL-924. Builder acknowledged the reply. I prompted each agent to check its inbox so I could capture both directions. Rafu delivered the content.

On Ledger Trio, Claude Builder, Grok 4.7 Tester and Grok running GPT-6.2 Sol for review and documentation shared one Ensemble. Rafu listed only Claude as an endpoint. Both Grok MCP menus lacked Rafu. I assigned the tasks through the visible terminals. The agents used the same project files. The session ended before the approval reply reached me. The saved Grok transcript records the original test command. It contains no result for the optional follow-up. I ran seven fresh supplemental checks independently in Edge, including CSV with combined title and category filters. All seven passed.

## Concurrency

Peak overlap reached 53 in the 64-terminal batch. 172 of 172 cases returned the expected answer on first response. Testing stopped at 64 to protect VM headroom.

| Sessions | Peak overlap | Correct once submitted | Median | Slowest | Rafu working set¹ |
| --- | --- | --- | --- | --- | --- |
| 4 | 4 | 4/4 | 4.27 s | 5.24 s | 136.2 MiB |
| 8 | 8 | 8/8 | 3.85 s | 4.39 s | 142.1 MiB |
| 16 | 16 | 16/16 | 3.82 s | 4.91 s | 150.3 MiB |
| 32 | 32 | 32/32 | 4.18 s | 5.65 s | 168 MiB |
| 48 | 47 | 48/48 | 4.40 s | 5.99 s | 184.8 MiB |
| 64 | 53 | 64/64 | 6.77 s | 9.51 s | 203.3 MiB |

¹ Point samples of Rafu working set during each batch. The Claude processes and their helpers are separate. Free physical memory and available commit measure different limits.

Each terminal received its own short expense calculation in a visible Claude Code session. Timing spans the user prompt through the first assistant text. The 64-terminal run used separate key events for submission and switching after fast combined events left prompts in the editor on 0.2.3. The difference in peak overlap cannot be attributed to the software change alone. Overlap counts simultaneous outstanding requests. Batches reuse sessions. This measures short tasks on one VM, not a sustained workload of large coding projects.

At 64 terminals, Claude and helpers used 12.63 GiB of private memory. Available commit fell to 1.09 GiB. Rafu was responding. Earlier 0.2.3 results were 49 overlapping requests and 64 open sessions.

## Guest results

| ID | Result | Area | Observation |
| --- | --- | --- | --- |
| WIN-01 | Pass | Claude messaging | A duplicated request using sea924 produced just message 3. Reviewer read and acknowledged it and replied TEAL-924 as message 4. Both reached Delivered. This run used manual inbox pickup. |
| WIN-02 | Pass | Gemini discovery | Gemini opened the correct Unicode folder and presented its trust prompt. |
| WIN-03 | Pass | Grok Build | Both Grok 4.7 and GPT-6.2 Sol started from the saved lineup and ran real tasks with the signed-in account. Native messaging remains blocked separately. |
| WIN-04 | Partial | Working folders | Cline and Kimi reached trust prompts in the right Unicode project. CMD wrote the expected files. Network shares and writes by these two providers remain unverified. |
| WIN-05 | Pass | Restore roles | The saved trio reopened stopped with all three role labels, model selection and named relationships. Each Fresh agent started. A restored message link needed reconnection. |
| WIN-06 | Pass | Ensemble names | Ledger Trio and Live arrows retained their names across builds and could be switched. The empty-name and Escape cases were covered in 0.2.3. |
| WIN-07 | Pass | Fit all | All 14 cards fit at reduced height. Twenty appeared at normal height. See the separate 64-card capacity capture. |
| WIN-08 | Partial | Provider setup | Antigravity and Codex reached sign-in. Claude and Grok were authenticated. Legacy Cursor CLI is separate and absent on this VM. The cloud run failed its Cursor terminal capture. |
| WIN-09 | Pass | Tab overflow | I opened terminal 20 through Terminals and used Ctrl+Shift+Tab to reach 19. The resulting marker contained OK19. |
| WIN-10 | Partial | Accessibility | All 45 focusable controls in Agents and all 65 in the split view had accessible names. Thirteen Tab and Shift+Tab samples visited ten unique IDs. Narrator speech was not tested. |
| WIN-11 | Pass | OpenCode lifecycle | Two normal clients shared port 28894. Private sessions used 61644 and 61665. Closing the first removed its service and left the second and shared listeners intact. The shared listener survived Rafu closing and was then stopped. |
| WIN-12 | Pass | Replace in files | Two files had unsaved changes after Replace. Alpha remained on disk until Save. Both files then contained Bravo with zero remaining matches. |
| WIN-13 | Pass | Git workflow | Reviewed a staged draft locally. Commit d4b9eaf saved only the first hunk at line 2. Line 30 stayed unstaged. |
| WIN-14 | Pass | Meeting notes | I checked required fields, reviewed synthetic notes and a question with Codex and Claude, cancelled both sends and verified the Markdown export. Recording and live sends were excluded. |
| WIN-15 | Pass | Foreground input | Four fresh launches on PowerShell 5.1 and 7.7.1 each wrote both terminal markers. Eight executable paths resolved. Deliberate focus loss stopped the test before completing the first marker. |
| WIN-16 | Pass | Usage totals | Rafu showed 41,081,104 recorded tokens for 146 sessions before the stress run. An independent sum grouped by assistant message ID matched exactly. |
| WIN-17 | Pass | Resume Reviewer | History restored the prior Claude review conversation in the original second card. The messages from the earlier build reappeared and I could reconnect the card. |
| WIN-18 | Pass | UTC labels | History and Usage showed UTC labels on filters, with timestamped session records. |
| WIN-19 | Partial | Clean installation | Both PowerShell package checks and the release hashes passed. The existing ARM64 VM still contains five runtime files. A clean x64 or ARM64 launch remains unproven. |
| WIN-20 | Pass | Grouped terminals | Terminal 14 wrote FOURTEEN. Switching between 9 and 14 preserved independent NINE and LAST values. |
| WIN-21 | Pass | Unicode files and conflict | 工.txt was saved separately from 作.txt. UTF-16LE retained its BOM, Ω and CRLF. Rafu cancelled a save on a conflicting external edit and preserved External version. |
| WIN-22 | Pass | Automatic Claude wake | On 0.2.4, one Builder prompt triggered both turns. Reviewer woke for message 3 and sent KIWI-317. Builder woke for reply 4 and acknowledged it. Both messages reached Delivered without manual inbox checks. |
| WIN-23 | Partial | Alignment | The terminal list columns align. The mixed lineup still places Remove at different horizontal positions and the long model label clips on small cards. Checked at 192 DPI only. |
| WIN-24 | Blocked | Three-way messaging | Claude reported no linked peers. Both Grok roles remained at Waiting for MCP. The in-terminal MCP panes showed no Rafu server. Both temporary profiles were removed after exit. |
| WIN-25 | Pass | Named links | The three user-defined names, role endpoints and directions persisted. Visual only appears explicitly on the lines. A disconnected message link instead says Offline. |
| WIN-26 | Fail | Rendering | Immediately after Fit all on the restored trio, two cards were blank and streaks cut across the third. A later frame was clear. The same issue also appeared under 0.2.3. Cause remains unassigned. |
| WIN-27 | Partial | Startup feedback | A message link correctly showed Offline, but the suggested fix was to start both terminals with MCP. Both had already been launched that way. No actionable provider-specific diagnosis followed. |
| WIN-28 | Pass | Build, test and document | Claude added title search. GPT-6.2 Sol in Grok found a 971-pixel overflow and retested Claude’s fix. I ran 49 checks on the finished app. I coordinated the handoffs explicitly. Grok Tester’s extra command was pending when the session ended. A separate seven-case rerun passed. |
| WIN-29 | Fail | Resume dialog alignment | Open History, choose a prior Claude session, select Resume in terminal with Prepare MCP checked. Wake Claude on receipt appears one character per line. The dialog spans nearly the full window at 1280 × 709. |
| WIN-30 | Pass | Live arrow direction | An amber arrow pointed to Reviewer during the request. The returned reply reversed it toward Builder. The final green label kept the reply direction and Delivered status. |

## Ensemble and editor

At 47% zoom the three labelled arrows now show role names and avoid the cards. An amber Visual only label identifies an illustrative connection. The earlier build hid the outer line behind the middle terminal. In the mixed lineup the Remove buttons remain staggered.

A three-pane CMD split completed 5,000 lines in the main pane and the shorter pane. Each shell wrote its own marker. The app preserved UTF-16LE and cancelled Save on a conflicting external edit.

## MCP coverage and reproduction

The [tool comparison](https://github.com/ameetdeshpande/rafu/blob/windows/docs/issues/windows-mcp-tools.md) documents five Windows MCP tools and 28 macOS tools. The Windows server focuses on messaging. This is a separate limitation from the missing Grok registration.

1. On Windows 11 ARM64, select Prepare MCP and Allow for a disposable Ensemble. Start one Claude Code Builder and two signed-in Grok Build 2.0.31 roles, one default and one using GPT-6.2 Sol.
2. Check all three from Terminals. Claude receives an endpoint while the Grok roles continue waiting. Both Grok MCP menus lack Rafu. Selecting a message link shows Offline.
3. Confirm that each agent can see the other two through Rafu before testing a genuine three-way request, correlated reply and receipt. Visual relationships and shared project files cannot establish delivery.
4. Choose a saved Claude conversation from History with Prepare MCP enabled and open Resume in terminal. The wake checkbox label wraps vertically near the right border. Check common window widths and 100%, 150% and 200% scaling.
5. From a restored trio at 192 DPI, start all three and click Fit all. Inspect the first painted frame and subsequent frames for black cards and diagonal streaks. Compare app output with VM display capture.

## Follow-up

All 45 focusable controls in Agents and all 65 in the split view had accessible names. Thirteen Tab and Shift+Tab samples visited ten unique IDs. Narrator speech was not tested.

Immediately after Fit all on the restored trio, two cards were blank and streaks cut across the third. A later frame was clear. The same issue also appeared under 0.2.3. Cause remains unassigned.

Before recommending the mixed-provider workflow, require two independent Grok endpoints, real receipts for each leg and a correlated reply. Fix the vertical wake label, add a diagnosis for unregistered providers and isolate the diagonal rendering defect. Recheck Narrator, 100% and 150% scales, clean installs and network shares.

- ZIP SHA-256 `e8f4a90f543e5466d1a918c4db2d8a5d761b185ff2f1a35450a1dc092c72d8ae`
- EXE SHA-256 `ebdcb53280a49fb4fe5c2685b2f13c90d099974238cbb7c995a811546ce9162c`
