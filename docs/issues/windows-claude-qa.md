# Windows QA follow-up · Two signed-in Claude sessions

See the [0.2.2 fixes and test evidence](windows-0.2.2-qa.md) for the next build. The results below apply to the earlier version.

30 December 2026 · Rafu 0.2.0 x64 · Windows 11 ARM64 · Claude Code 2.1.356 · disposable local workspace with spaces. This extends the [Windows QA register](windows-0.2.0-qa.md). All prompts were synthetic. Only the local QA conversations were checked. Live model replies and local token counts do not establish account quota or cost.

## What worked

- Save a lineup with Builder and Reviewer using the default Claude Code profile. Start all. After the user trusts the folder in both visible terminals, both agents respond independently. Builder returns 126 for 18 × 7 and Reviewer returns 68 for 81 − 13.
- History finds both sessions. Filtering by Reviewer returns one match. Its detail view contains the expected prompt and reply.
- Exit Reviewer normally and resume its session from History. Asked only for the previous role and number, the resumed agent recalls Reviewer and 68. All three test terminals exit cleanly. Reopening the workspace executes nothing.

## Confirmed findings from the original register

- **WIN-01** — Adding the visual link gives two cards and one line. The Builder's MCP server list has no Rafu server. No native send, receive, acknowledgement or reply was possible in 0.2.0. The two independent responses are a control.
- **WIN-05** — After Save, close and reopen, three stopped cards say Command Prompt. The lineup still names both Claude roles. Preserve identities on new saves. Do not infer missing historical metadata by guessing.

## Additional findings

### WIN-16 · P2 · Usage misses both one-turn conversations

Load Claude Code under Usage after the first two replies. Both sessions appear with no counts and a warning that two large sessions were sampled. Each file is only about 323 KB. Both contain assistant usage in the middle, around byte 207,000. After a follow-up in Reviewer, Rafu reports 39,005 and one of two sessions counted. This matches only the latest turn. The local records contain 38,996 for Builder and 38,954 plus 39,005 for Reviewer, summing input, cache creation, cache read and output once per distinct assistant message. Two content parts repeat the same usage for each first turn.

**Acceptance** — Provide a complete local count for these sessions, including the middle records. Verify 38,996 and 77,959 respectively against synthetic fixtures with repeated message IDs, plus 116,955 overall. Retain responsiveness with large files. Distinguish partial scans, unknown values and genuine zeros. Verify that refresh and resume do not double count.

### WIN-17 · P2 · History resume separates the conversation from its role and link

After exiting Reviewer, select the conversation in History and choose Resume in terminal. The third card has the conversation but only a Claude Code label. The link still terminates on the exited Reviewer card. A user cannot tell which card now owns the role from the board alone.

**Acceptance** — Make the choice of a new card or the stopped role explicit where the session can be identified safely. Retain the role on a confirmed resume. Show a clear disconnected state and an explicit way to reconnect. Never transfer a live route, pending approvals or queued messages silently.

### WIN-18 · P3 · Session times have no timezone

History showed 15:34 and 15:35 for prompts at 21:04 and 21:05 on the Windows clock (UTC+05:30). The offset matches UTC, but the UI gives no zone.

**Acceptance** — Display local times consistently or label the timezone. Verify sorting and date filters across midnight and different UTC offsets.

## Repeat run with shared files

A fresh pair opened with zero links. The tester prompted each step separately. Builder wrote a synthetic draft with an ID and a boundary error. Reviewer received only the filename and review task, read the ID, caught the error and added a new review code. Builder read the review, reproduced both identifiers and wrote the corrected rule to a third file. The tester checked all three files independently in Windows. The new threshold rejected 17 and accepted 18 and 19. The original rejected 18. Refresh made the new files visible in Explorer and the corrected file opened in the editor.

This demonstrates a manual handoff through a shared folder. WIN-01 remains open for a live transport test.

**WIN-16 repeat evidence** — After the file exercise, Usage displayed 276,738 for three of four conversations. All four contained local usage. The additional Builder conversation held 198,206 tokens across five distinct assistant messages and the additional Reviewer conversation held 117,737 across three. Across the four sessions the local sum was 432,898. The deficit of 156,160 equals the four first-message counts (38,996 + 38,954 + 39,234 + 38,976). The comparison uses synthetic test sessions only.

## Follow-up for 0.2.1

All three additional findings are **Changed, awaiting Windows retest**. The [0.2.1 report](windows-0.2.1-qa.md) links the test build, results and remaining checks. The original Windows 11 observations above apply to 0.2.0.

- **Claude usage (WIN-16)** — [Count each assistant ID once per session](https://github.com/ameetdeshpande/rafu/commit/18f380333041943437d78a58de0ab529ea081d40). A [four-session regression](../../windows/src/agents/usage.rs) also checks the two added conversations. The two-session sum goes from 77,950 to 116,955 after resume. The four-session sum is 432,898. Refresh must preserve both totals. Compare the same records in the guest. A local total does not show the account quota.
- **Role on resume (WIN-17)** — [Confirm a new card or a stopped role](https://github.com/ameetdeshpande/rafu/commit/18f380333041943437d78a58de0ab529ea081d40). Check that the signed-in Reviewer recalls the previous reply. Check that no pending approval, message or live route follows the role. Reconnect explicitly.
- **Session time (WIN-18)** — [Show and filter in UTC](https://github.com/ameetdeshpande/rafu/commit/18f380333041943437d78a58de0ab529ea081d40). Check that 21:04 and 21:05 at UTC+05:30 show as 15:34 UTC and 15:35 UTC. Repeat the date filter across midnight.

**Live links (WIN-01)** still need two real clients to discover and use the Rafu tools. The synthetic process check in the report measures the transport. The shared-file exercise above required a person to prompt both agents.
