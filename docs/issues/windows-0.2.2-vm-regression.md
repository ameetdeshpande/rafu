# Rafu 0.2.2 · Windows 11 regression

**17 of 21 checks passed, up from 13 on 0.2.1. Three checks remain partial and Cursor is blocked. Grouped terminals, Unicode filenames and PowerShell input now pass. The runtime fix needs a clean machine to confirm.**

30 December 2026 · Windows 11 ARM64 build 26100 in VMPal · 9 virtual CPUs · 16 GiB configured · 192 DPI · x64 portable app

The portable package was installed at 10:43:47 PM IST on 30 December 2026, alongside the earlier versions. It is unsigned. The installed executable and ZIP matched the cloud hashes. Both loader checks succeeded. The test used isolated application data, synthetic projects and a copied Ensemble. The system execution policy was unchanged.

[Package](https://github.com/ameetdeshpande/rafu/actions/runs/52798720752/artifacts/18260617804) · [Runner](https://github.com/ameetdeshpande/rafu/actions/runs/52798720752) · [Source](https://github.com/ameetdeshpande/rafu/commit/e1d916a85eafb5a88dc44436adb088f126d843a7) · [0.2.1 baseline](https://github.com/ameetdeshpande/rafu/blob/windows/docs/issues/windows-0.2.1-vm-retest.md)

## Development exercise

The main development exercise used two signed-in Claude Code 2.1.356 roles. Builder created Pocket Ledger, an offline expense tracker. Reviewer prepared eight black-box scenarios and found that entering 12,50 saved ₹1,250. Builder corrected the parser. The revised app passed 21 automated browser checks in Edge on Windows, including the new comma cases, restart persistence, input validation, literal user text, filters, CSV quoting, delete, undo and phone-width layout.

In a separate visible Edge window, three expenses totalled ₹2,415.00 after reload. Filtering for Food returned the single ₹785.25 item. The comma issue belonged to Pocket Ledger and was fixed during the exercise.

## Live terminal communication

Builder sent FIR-822 twice with retry key fir822. Both attempts returned message 3. Reviewer acknowledged 3, added QA-417 and replied with message 4. Builder retrieved the exact reply and acknowledged it. The link was disconnected and reconnected. After restart the saved roles remained stopped and the default returned to Ask.

With 32 signed-in Claude sessions open after their batch, terminal 29 sent its ₹1,298.75 result and BIRCH-55 through Rafu MCP. Terminal 30 combined it with ₹1,318.75 and replied with the correct ₹2,617.50 total. Rafu marked messages 5 and 6 Delivered. The test used Allow. Each recipient was prompted to check its inbox. Rafu explains that approval alone does not wake a model.

## Concurrency

The largest batch had 64 distinct Claude sessions in one Ensemble. All 64 requests overlapped and returned a response. 63 completed the calculation on the first attempt. Terminal 57 read case 165 literally and described the instructions. With an explicit request to calculate, it returned the correct 3,458.75. The timing table retains the first attempt.

| Sessions | Peak overlap | Correct on first try | Median | Slowest | Rafu working set¹ |
| --- | --- | --- | --- | --- | --- |
| 4 | 4 | 4/4 | 3.83 s | 4.07 s | 171.4 MiB |
| 8 | 8 | 8/8 | 3.60 s | 4.07 s | 177.2 MiB |
| 16 | 16 | 16/16 | 3.62 s | 3.96 s | 186 MiB |
| 32 | 32 | 32/32 | 3.71 s | 6.32 s | 268.6 MiB |
| 48 | 48 | 48/48 | 3.82 s | 4.78 s | 288.4 MiB |
| 64 | 64 | 63/64 | 5.54 s | 7.57 s | 309.2 MiB |

¹ Point samples for Rafu processes, including four MCP helpers for batches of 32 or more. Claude memory is separate. At 64, the combined Rafu sample was 309.2 MiB.

The tester prefilled individual prompts through the visible Rafu terminals and submitted them in quick succession. Each case asked for the count and sum of December travel expenses, excluding other dates and categories. The 64-session batch required reading a second file. Elapsed time runs from the local user-message timestamp to the first text answer, including file reads. Peak overlap counts distinct session intervals that intersect. Each size ran once. The results cover short tasks only. Sustained parallel development capacity and the product limit remain unknown.

During the 64-session batch, the main Rafu process used about 248 MiB of working set. Claude processes including helpers used about 12.8 GiB of private bytes. Windows reported 1,578 MiB of remaining commit capacity at the lowest sample. The test stopped there. Available physical memory was still about 6.6 GiB. Closing the test Ensemble removed its Claude and Rafu processes and restored about 15.2 GiB of available commit capacity.

## Guest results

| ID | Result | Area | Observation |
| --- | --- | --- | --- |
| WIN-01 | Pass | Claude messaging | Builder retried FIR-822 and received the same ID twice. Reviewer replied with QA-417. Both messages showed Delivered. A second exchange succeeded between terminals 29 and 30 with 32 Claude sessions open. |
| WIN-02 | Pass | Gemini discovery | The installed Gemini CLI opened the correct Unicode project and asked for folder trust. No provider sign-in was attempted. |
| WIN-03 | Blocked | Cursor Agent | Rafu disabled launch and explained that it could not verify a native Windows agent command. A working Cursor Agent was unavailable for this test. |
| WIN-04 | Partial | Working folders | Cline and Kimi showed the correct spaced Unicode path. CMD wrote files in it. I stopped at the agents’ trust screens. Mounted network paths and writes from those agents remain untested. |
| WIN-05 | Pass | Restore roles | The saved Builder and Reviewer returned stopped. The next session defaulted to Ask and carried no pending messages. The test pair used Allow while active. |
| WIN-06 | Pass | Rename an Ensemble | The dialog rejected an empty name. Enter saved FIR QA, Escape cancelled an edit and the name persisted across restart. |
| WIN-07 | Pass | Fit all | The 14-card layout fit at reduced height. All 20 cards and then 64 live Claude cards fit in their respective overviews. At 64, some role labels truncate. |
| WIN-08 | Pass | Provider setup | Codex and Claude reached meeting review. Version probes succeeded for seven installed CLIs. Codex and Antigravity opened their sign-in screens without authentication. |
| WIN-09 | Pass | Tab overflow | Selecting standalone terminal 20 revealed its tab. Ctrl+Shift+Tab reached 19, where a command wrote OK19. Tab navigation also reached terminal 64. |
| WIN-10 | Partial | Accessibility | Tab and Shift+Tab reached 10 distinct controls in 13 focus samples. The probe reported unnamed focusable controls, including three combo boxes and one edit field in Agents. Narrator speech remains unverified. |
| WIN-11 | Pass | OpenCode lifecycle | Two normal clients shared one listening service. It survived closing each. Each private launch created its own service and closing it removed only that pair. The shared service was still listening after Rafu closed. |
| WIN-12 | Pass | Replace in files | Two matches in two files opened as unsaved edits. The originals stayed on disk until Save. Searching again returned zero matches for Alpha and both files contained Bravo. |
| WIN-13 | Pass | Git workflow | A disposable repository committed only the line 2 change. Line 30 stayed unstaged. Missing Git and a folder outside a repository produced distinct guidance. |
| WIN-14 | Pass | Meetings | The form showed required-input guidance. Codex and Claude previews included only the synthetic note and question. Both were cancelled. Exported Markdown matched. Audio and live sends were excluded. |
| WIN-15 | Pass | Foreground input | All four normal cold starts wrote both marker files on PowerShell 5.1 and 7.7.1. On deliberate focus loss the guard stopped before either marker. All eight path checks passed. |
| WIN-16 | Pass | Usage totals | Rafu showed 1,743,686 tokens for eight QA sessions and 2,296,923 for ten. Both matched an independent count by assistant message ID before the development and load tests. |
| WIN-17 | Pass | Resume Reviewer | History restored the actual QA-417 reply to the saved Reviewer card. The Ensemble stayed at two cards and did not silently reactivate live links. |
| WIN-18 | Pass | UTC labels | History and Usage identified UTC in the timestamps and filters. |
| WIN-19 | Partial | Clean installation | The new EXE has no direct Visual C++ redistributable import. The packaged loader passed both shells. The earlier runtime remains installed, so fresh x64 and ARM64 startup without it still needs verification. |
| WIN-20 | Pass | Grouped terminals | Terminal 14 became readable at 192 DPI. Selecting it wrote FOURTEEN. Switching 9 → 14 → 9 → 14 via Show pane preserved independent shell values NINE and LAST. |
| WIN-21 | Pass | Unicode filenames | 工.txt and 作.txt were distinct in Files, tabs and search. The project title and CMD displayed 工作 correctly. Saving 工.txt changed only code point 24037. The other file stayed intact. |

## Ensemble and editor

The older Ensemble reopened with saved cards, a note, image, strokes, diagram and generated chart. Malformed JSON blocked Apply. A new note was edited, dragged, linked to a second card and saved. After restart the copy had seven cards and two links. The original file hash was unchanged. The visual link and the live agent connections were tested separately.

Both the main CMD pane and a shorter split reached DONE-5000 and returned to a prompt. Three panes wrote independent markers. UTF-16LE, BOM, Ω and CRLF survived editing. The editor cancelled a conflicting save and preserved an external change. The partial Git commit and both search replacements were verified on disk.

## Follow-up

The 30-second UI Automation probe recorded focus IDs 2, 3, 4, 5, 6, 7, 8, 11, 12, 13, 12, 11, 8. It found 4 unnamed focusable controls out of 41 in Agents, 21 of 65 in the split view, 23 of 95 on the 20-card Ensemble and 1 of 25 in Meetings. The live messaging view had 0 of 24. Verify the edit and combo box names, custom terminal elements, focus order and spoken output with Narrator.

A single capture after maximizing and fitting an older Ensemble showed streaks across the cards. The next view was clear. Further resizing and reopening did not reproduce it. The source could be Rafu, the graphics stack or VM capture. Treat this as an observation pending reproduction.

Before release, verify first launch without the runtime on fresh x64 and ARM64 images, check accessible names and Narrator speech, and test trusted provider writes and network-path handling. Keep Cursor blocked until a supported native agent can be verified. Retest sustained coding workloads separately from this short concurrency test.

- ZIP SHA-256 `40fd91c05c92293922c0e6175e29c7e9d28185206158a9e4886879f1f2857e75`
- EXE SHA-256 `cb976ba200016f637ee562a192e931fed4e13372725d6da701c4c934a6c42d29`

See the [0.2.3 verification report and guest retest steps](windows-0.2.3-qa.md) for the next build.
