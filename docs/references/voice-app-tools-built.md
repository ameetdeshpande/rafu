# Voice app tools as built (Meetings, Up next answers, small tools, meeting reads)

- Applies to: `Sources/RafuCore/Voice/VoiceMeetingTools.swift`, `VoiceRequestTools.swift`, `VoiceAppTools.swift`; `Sources/RafuApp/Voice/VoiceToolExecutor+Meetings.swift`, `+Requests.swift`, `+App.swift`, `VoiceMeetingReading.swift`, `VoiceConfirm.swift`; `Sources/RafuCore/Meetings/Contracts/MeetingPreferences.swift`.
- Last verified: 2026-11-29, macOS 27.2. Built and merged on `main`. Test counts for these packages alone are not in the handoff. No live hand test with a real voice session is in the handoff.

## Rule or observed behavior

### Meetings control (V1A)

- Tools: `meetings_open`, `meetings_status`, `meeting_record` (`action`: start, stop, pause, resume). Replies hold fixed state words only (no title, count, date or text).
- Start always shows the Confirm card, with no "Allow for This Session". **The voice session closes before the recording starts** (`closeForRecording`, 3 s close wait). Reason in the code: the voice engine uses voice processing, which stopped the call-audio tap in the capture check ([`meeting-audio-capture.md`](meeting-audio-capture.md)).
- **Voice key guard while recording.** `VoiceMeetingGuard.isOn` is `true`. While a recording runs or is paused, the voice key opens no session and shows "Voice is off while a meeting records." Meetings capture hand check 8 (the voice key during a recording) decides whether `isOn` can become `false`. That check is not done.
- **The Confirm card needs a workspace window.** With none, the action is refused and voice says where the visible control is ("I opened Meetings. Select Start Recording there."). Not solved, only refused safely.

### Up next answers (V1B)

- Tools: `agent_requests` (list: agent, terminal title, kind, whether voice can answer; never the text) and `agent_request_answer` (`allow` or `deny`, optional `terminal`).
- The Confirm card shows the **whole request** or voice refuses. `VoiceRequestCard.lines` returns `nil` (refuse) when the request is terminal-only, a question, a plan, a notice or a file change, or when its text does not fit exactly: at most 7 lines, 240 characters a line, 14 wrapped lines at 44 columns (a wide character counts 2). A cut is never shown.
- Same store and checks as the row and the peek: the answer goes through `AgentRequestStore.choose`, and the request is **read again before choose**, so a stale or answered request is refused.
- Claude Code and Codex only. Antigravity requests are not answered by voice.
- **Confirm card safety fix** (`requiresFullCard`): Cancel is the default button; the buttons are "Allow" and "Deny" (not "Confirm"); the inline speech card shows "Read the card in Rafu" with no one-click approval; the menu approve item is disabled; the sheet is taller (460 pt, against 240 pt for a short app card). `allowsQuickApproval` is `!requiresFullCard`.

### Small app tools (V1C)

- `new_window`, `now_playing` (`play_pause`, `next`, `previous`), `agent_resume` (`claude`, `codex`, `agy`). Voice gets no track name, no session title and no transcript. `agent_resume` adds a visible terminal node and follows the board's Agent control (Off refuses, Ask shows the card, Allow runs).

### Voice reads meetings (V2)

- The switch is `meetings.voiceAccess` (Settings ▸ Meetings ▸ "Allow Voice to read your meetings"), default **off**, and it is **read at each call**, never cached. Off: each reading tool answers with `voiceOffMessage` and nothing else, and does not make the Meetings feature.
- Reading tools: `meeting_find`, `meeting_text` (6,000 characters a part), `meeting_show`, `meeting_ask` (fills the Ask box; the user presses Ask), `meeting_copy` (Markdown to the clipboard), `meeting_speaker_name` (Confirm card each time).
- **`meeting_read` stays reserved** (a hidden board tool name), so the voice tool is `meeting_text`; `meeting_search` is also reserved, so the voice tool is `meeting_find`. `VoiceAppToolAreas.reservedNames` and `VoiceToolAreaTests` enforce this.
- **The debug transcript never writes the args or output of a meeting tool** (a title or text could leave in it). The Meetings diagnostics log records that a read happened and its sizes only.

### Tests

- Two voice schema tests had pinned the three areas as empty. They were fixed on `main` when the areas got tools.

## Why it matters

- Voice is the first receiver of meeting text that is not the user's own CLI agent. The switch is separate from "Allow agents to read your meetings" on purpose.
- A Confirm card that cannot show the whole request is not consent. The refuse rule is the safe result.

## Verification

```bash
swift test --filter "VoiceToolAreaTests|VoiceToolSchemaTests|VoiceAppToolSeamTests|VoiceSourcePolicyTests"
./script/test.sh --no-parallel
```

## Related code, ADRs, and phases

- [`voice-app-tool-seam.md`](voice-app-tool-seam.md) (the seam), [`gpt-live-protocol.md`](gpt-live-protocol.md), [`meeting-diagnostics.md`](meeting-diagnostics.md).
- Decisions: voice through the live voice service ([`0035`](../decisions/0035-voice-through-gpt-live.md)), answering agent requests from Up next ([`0042`](../decisions/0042-answer-agent-requests-from-up-next.md)), Meetings scope and agent access ([`0047`](../decisions/0047-meetings-scope-app-data-storage-and-agent-access.md)). Phases: [`voice-control.md`](../plans/phases/voice-control.md), [`meetings.md`](../plans/phases/meetings.md).
