# Voice app-tool seam (areas; the tools are built since 2026-11-29)

> Update 2026-11-29 (later): the three areas now have tools. See [`voice-app-tools-built.md`](voice-app-tools-built.md). The statements below about "no tool" and "not solved" describe the seam when it was merged. The no-window case is now a safe refusal with a spoken pointer to the visible control, not a solution.

- Applies to: `Sources/RafuCore/Voice/VoiceToolArea.swift` (`VoiceToolArea`, `VoiceAppToolAreas`), the three empty areas `VoiceMeetingTools`, `VoiceRequestTools`, `VoiceAppTools`, and `VoiceToolExecutor.routeAppTool` with the stubs in `VoiceToolExecutor+Meetings.swift`, `+Requests.swift`, `+App.swift`.
- Last verified: 2026-11-29, macOS 27.2. Both test modes passed on `main` after the merge. No tool exists in any area, so the voice backend sees no change.

## Rule or observed behavior

- An area is data in the core target (tool list, risk table, persona rules) plus one runner in the app target. A later package (Meetings control, Up next answers, small app tools) fills only its own two files and does not open the shared voice files.
- Tool names must not be `CanvasAgentTool` names. The executor sends every name that is a `CanvasAgentTool` raw value to the board path first (also the hidden ones), so an area tool with such a name can never run. Example: a "read a meeting by voice" tool cannot be named `meeting_read`, because that is a hidden board tool. `VoiceAppToolAreas.reservedNames` lists these names (and the orchestrator, view, work-order and meta names); `VoiceToolAreaTests` runs `problems(in:reserved:)` on the real areas, so a bad name fails a test and not a live voice session.
- Other checks of `problems`: a name in two areas, a tool with no risk entry, a risk entry with no tool, a name that is not lower-case letters, digits and `_` (1 to 64 characters, first a letter), a parameter schema that is not a closed object, two areas with the same id.
- Dispatch order is unchanged: phase-two names, then board tools, then the fixed `switch`, then (new) `routeAppTool`, then `unknown_tool`.
- An app tool is not tied to a board, so it is in the `.rafu` scope list only, not in the `.ensemble` scope.
- A Confirm request can be made with no board (`VoiceConfirmRequest(appTool:…)`): `tool` and `boardID` are `nil`, `toolName` is always set. App requests offer no session grant by default and the grant key is `app|<name>`. Board requests keep their grant key byte for byte.
- Text bounds on an app request go through `CanvasAgentText.singleLine(_:limit:)`. That function appends an ellipsis after `limit` characters, so its result can be `limit + 1` characters long (it is not a hard cap). A test that checks "at most N characters" must allow N + 1, or the caller must cut one character earlier.
- A Confirm card needs a workspace window. With only the Meetings window open an app request answers `no_window`. This is not solved; the Meetings voice package must solve it before "start recording" can work.

## Why it matters

- The tool list and backend instructions sent to the voice backend are byte-equal to before (tests hold the names and order). A silent change would alter cost and behavior.
- The user answered yes on 2026-11-29: voice may do actions that are not board tools. The amendment is in the decision record about voice through the live voice service (ADR 0035), dated 2026-11-29. The areas still have no tool; the amendment says the final tool names come from the code at each merge.

## Reproduction or evidence

- `Tests/RafuCoreTests/Voice/VoiceToolAreaTests.swift`, `VoiceToolSchemaTests.swift`, `Tests/RafuAppTests/Voice/VoiceAppToolSeamTests.swift`. Test counts for this package alone are not in the handoff.

## Verification

```bash
swift test --filter VoiceToolAreaTests
swift test --filter VoiceToolSchemaTests
swift test --filter VoiceAppToolSeamTests
swift test --filter VoiceSourcePolicyTests   # no logging in Sources/RafuApp/Voice
```

## Related code, ADRs, and phases

- [`gpt-live-protocol.md`](gpt-live-protocol.md), [`../plans/phases/voice-control.md`](../plans/phases/voice-control.md) (work log 2026-11-29).
