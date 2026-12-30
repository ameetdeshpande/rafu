# Rafu 0.2.3 · Windows 11 regression

**20 of 28 checks passed. Claude woke and replied automatically. Both Grok agents did real work, but their connecting lines carried no Rafu messages.**

31 December 2026 · Windows 11 ARM64 build 26100 in VMPal · 9 virtual CPUs · 16 GiB configured · 192 DPI · x64 portable app

Installed side by side at 12:01:49 AM IST on 31 December 2026. The unsigned portable app matched the build digest. The x64 executable ran on Windows 11 ARM64 in VMPal. The existing runtime was left intact.

[Package](https://github.com/ameetdeshpande/rafu/actions/runs/52812509824/artifacts/18266613931) · [Runner](https://github.com/ameetdeshpande/rafu/actions/runs/52812509824) · [Source](https://github.com/ameetdeshpande/rafu/commit/e3b72614d6a06a0fe3fbbd3c5141118abbc0aa9b) · [0.2.2 baseline](https://github.com/ameetdeshpande/rafu/blob/windows/docs/issues/windows-0.2.2-vm-regression.md)

## Development exercise

The first Claude pair implemented monthly budgeting and reviewed it. I reproduced two defects in Edge before the mixed team started. An empty month with a saved budget disappeared from the list, and the progress bar had no visible fill. Claude fixed both. The two tests then passed.

I ran 28 offline Edge checks and five targeted checks on the final HTML in the Windows guest. December spending of ₹2,110.80 left ₹889.20 against a ₹3,000 limit. Filtering by category left the balance unchanged. November retained a separate limit after restart. At 390 pixels the page fit without horizontal overflow.

## Live terminal communication

I approved no provider dialogs. The user accepted Claude’s development channels in both test panes. I connected the terminals, selected Allow and gave Builder one prompt. Two sends with the same key became ID 3. Idle Reviewer woke, acknowledged IVY-823 and returned OAK-517 in ID 4. Builder woke and acknowledged the reply. Both reached Delivered without any manual pickup.

Ledger Team had three visible terminals. Claude wrote READY (BLD-7Q3K). Grok 4.7 sent TEST (TST-4M8V). GPT-6.2 Sol in the second Grok reviewed both (REV-6P2J). Claude acknowledged both codes in DONE (BLD-9D5X). Grok verified the build (VER-2H6N). GPT wrote GUIDE (RLS-3K7W). The agents read each other’s project files directly using a wait script. This tests a shared-folder workflow. Rafu had no live Grok endpoint. I restored Grok 4.7 as the CLI default after the run.

## Concurrency

49 requests overlapped in the largest batch. 172 of 172 cases returned the expected answer once submitted. In the 64-session batch, 15 prompts stayed in the input field after rapid Enter and tab switching. I pressed Enter again on those terminals. This run demonstrated 49 overlapping requests, down from 64 in the prior run. The cause may include keystroke timing.

| Sessions | Peak overlap | Correct once submitted | Median | Slowest | Rafu working set¹ |
| --- | --- | --- | --- | --- | --- |
| 4 | 4 | 4/4 | 4.63 s | 5.21 s | 170 MiB |
| 8 | 8 | 8/8 | 3.82 s | 4.65 s | 174.5 MiB |
| 16 | 16 | 16/16 | 3.96 s | 4.77 s | 184.7 MiB |
| 32 | 32 | 32/32 | 4.09 s | 9.16 s | 202.1 MiB |
| 48 | 42 | 48/48 | 4.68 s | 6.76 s | 218.5 MiB |
| 64 | 49 | 64/64 | 6.98 s | 9.86 s | 235.9 MiB |

¹ Point samples of Rafu working set during each batch. The Claude processes and their helpers are separate. Free physical memory and available commit measure different limits.

Each case was a separate prompt entered into a visible Claude Code terminal. A faster key sequence was used at 64, so comparisons are approximate. The six batches reused terminals and added fresh ones at each step. Timings span the recorded prompt through the first assistant text. Peak overlap counts simultaneous open requests. These are short expense calculations, not long-running software builds.

At 64 terminals Claude and helpers used 12.41 GiB of private memory. Available commit fell to 1.31 GiB. Rafu was responding. I stopped at 64 to avoid exhausting this VM.

## Guest results

| ID | Result | Area | Observation |
| --- | --- | --- | --- |
| WIN-01 | Pass | Claude messaging | Builder sent IVY-823 twice with one retry key. Both attempts mapped to message 3. Reviewer acknowledged it and returned OAK-517 as reply 4. Rafu showed both Delivered. |
| WIN-02 | Pass | Gemini discovery | The installed Gemini CLI started in the correct Unicode folder and reached its own trust prompt. |
| WIN-03 | Pass | Grok Build | Rafu found the native ARM64 executable. Its explicit sign-in check passed. Grok 4.7 replied GROK-823 221 to a live arithmetic prompt. A second Grok ran GPT-6.2 Sol. This covers Grok Build, not a separate legacy Cursor executable. |
| WIN-04 | Partial | Working folders | Grok ran in the spaced Unicode project. Cline and Kimi displayed the right path before trust. CMD wrote markers. Network shares and writes from Cline and Kimi remain untested. |
| WIN-05 | Pass | Restore roles | IVY QA restored Builder and Reviewer stopped, with no active connection. Ledger Team restored three stopped cards and three visual links. Control reverted to Ask. |
| WIN-06 | Pass | Rename an Ensemble | An empty name disabled Save. Enter saved IVY QA, Escape discarded the next edit and a relaunch preserved the original change. |
| WIN-07 | Pass | Fit all | All 14 cards were visible in a short window. All 20 fit after maximizing. The 64-card layout is shown in the capacity section. |
| WIN-08 | Pass | Provider setup | The eight installed CLIs were probed. Codex and Antigravity reached sign-in. Gemini, Cline and Kimi reached trust prompts. Claude and Grok performed actual work. |
| WIN-09 | Pass | Tab overflow | Selected terminal 20 through Terminals. Ctrl+Shift+Tab exposed 19. It wrote OK19 in the expected folder. |
| WIN-10 | Partial | Accessibility | Windows UI Automation found zero unnamed focusable controls among 44 in Agents and 66 in the split view. Thirteen Tab and Shift+Tab samples reached ten distinct IDs. Narrator speech remains unverified. |
| WIN-11 | Pass | OpenCode lifecycle | Two normal clients shared listener 28894. It survived both closes. Private listeners 50536 and 50557 disappeared independently. After Rafu closed I stopped the idle test service and verified cleanup. |
| WIN-12 | Pass | Replace in files | Two unsaved edits left Alpha on disk until Save. Both files contained Bravo afterward and a new search returned zero matches. |
| WIN-13 | Pass | Git workflow | Staged only the line 2 hunk and reviewed the draft preview locally. Commit 52f445a left line 30 unstaged. A non-repository and missing Git produced separate guidance. |
| WIN-14 | Pass | Meeting notes | Required-field guidance appeared. Both Codex and Claude showed the synthetic notes and question before sending. Both previews were cancelled. The exported Markdown matched. Audio and live sends were excluded. |
| WIN-15 | Pass | Foreground input | Four launches across PowerShell 5.1 and 7.7.1 wrote both terminal markers. Deliberate focus loss stopped input. Eight path checks passed. |
| WIN-16 | Pass | Usage totals | The app showed 23,605,094 recorded tokens for 79 QA sessions before stress testing. An independent count grouped by assistant message ID matched exactly. |
| WIN-17 | Pass | Resume Reviewer | The saved Reviewer reopened its actual budget defects in the original second card. No additional terminal or active live connection appeared. |
| WIN-18 | Pass | UTC labels | History identified UTC in the filter and timestamps. Usage identified UTC in its filter. |
| WIN-19 | Partial | Clean installation | The portable executable loaded under both PowerShell versions and has no direct VC++ redistributable import. Prior runtime files remain on this VM. Clean x64 and ARM64 startup remain unverified. |
| WIN-20 | Pass | Grouped terminals | Terminal 14 wrote FOURTEEN. Show pane switched 9 → 14 → 9 → 14. Each retained its own value, NINE or LAST. |
| WIN-21 | Pass | Unicode filenames | 工.txt and 作.txt appeared separately. Editing 工 changed only code point 24037. File 20316 retained its original text. The project heading displayed 工作. |
| WIN-22 | Pass | Automatic Claude wake | With the development channel accepted in both panes and the test pair set to Allow, one initial Builder prompt triggered Reviewer and then woke idle Builder. Neither needed a manual inbox prompt. No loop followed. |
| WIN-23 | Partial | Alignment | Toolbar selectors and the Running and Close columns line up at 192 DPI. The 14-card view still wraps unevenly. Identical Grok labels and hidden connections need work. Other scaling levels were not exercised. |
| WIN-24 | Blocked | Three-way live links | All three cards ran on Ledger Team. Only Claude was a Rafu messaging endpoint. The two Grok sessions exchanged project files with Claude. No native Grok delivery or automatic wake was demonstrated. |
| WIN-25 | Blocked | Connection names | Link plus the second header drew a line. Right-click and double-click gave no naming control. A long edge ran behind the middle terminal until the cards were moved. The saved lines were visual only. |
| WIN-26 | Fail | Rendering under load | Two consecutive captures of a three-pane split showed black areas and diagonal streaks over the header and explorer after 5,000 lines. Switching windows cleared the damage. Attribution to app, compositor or VM is unresolved. |
| WIN-27 | Fail | Startup feedback | Claude printed “no MCP server configured with that name” in both panes while Rafu reported Wake armed. Both live wakes then worked. This warning can easily be mistaken for a failed setup. |
| WIN-28 | Pass | Build, test and document | Claude fixed two independently reproduced bugs. Grok tested. GPT-6.2 Sol in a second Grok reviewed the changes and wrote GUIDE.md. Six messages cited peer codes through project files. The final app passed 33 independent checks. |

## Ensemble and editor

The saved Ledger Team retained its three lines and positions. With the cards in a row the outer connection ran behind the middle card. Moving the cards into a triangle made all three visible. There was no name editor on click, double-click or right-click.

CMD printed 5,000 lines and returned to the prompt twice. All three split panes wrote the correct markers. An external file change cancelled Save. A UTF-16LE file retained its BOM, Ω and CRLF after editing.

## Follow-up

Windows UI Automation found zero unnamed focusable controls among 44 in Agents and 66 in the split view. Thirteen Tab and Shift+Tab samples reached ten distinct IDs. Narrator speech remains unverified.

During the three-pane command-line exercise the top bar and Files area turned black and showed diagonal streaks in consecutive VM captures. Switching windows restored the normal view. This recurs after a similar frame in 0.2.2. Capture the app and VM display separately to isolate the cause.

Prioritize genuine Claude ↔ Grok links, editable connection names and distinct role labels. Verify a labelled three-way exchange with receipt IDs after reopening. Reproduce the damaged frames under sustained output. Follow up on the channel startup warning, Narrator, clean machines, network paths and scaling at 100% and 150%.

- ZIP SHA-256 `bd1c2280093a6ddc1ae1a83bb6aea8920a420445dd1aab3a09aab29c4aade231`
- EXE SHA-256 `ca9ced82c16f2ac9b517e1f69abb0910cfdcf2f9bb58cd2faef20ca28e34779f`
