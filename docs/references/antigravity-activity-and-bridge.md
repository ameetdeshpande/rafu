# Antigravity (`agy`) activity tracking and the Ensemble bridge

- Applies to: `Sources/RafuCore/AgentTracking/AgentHookAntigravityInput.swift`, `Sources/RafuAgentEventHelper/AgentEventHelper.swift`, `Sources/RafuCore/CanvasBridge/AntigravityToolServerConfiguration.swift`, `CanvasBridgeLaunch.swift`, `Sources/RafuCore/Launcher/LauncherAppLocator.swift`, and the OSC 7501 handler of the terminal layer.
- Last verified: `agy` 1.5.20, macOS 27.2, 2026-11-29. Built and merged on `main`. Hand tests T-A1 to T-A4 of the decision record about Antigravity ([`0050`](../decisions/0050-antigravity-as-a-supported-agent.md)) are still open. Test counts for these packages alone are not in the handoff.

## Rule or observed behavior

### Activity tracking

- Hooks: four events use the **flat** handler list form in `hooks.json`: `SessionStart`, `PreInvocation`, `PostInvocation`, `Stop`. The tool events (`PreToolUse`, `PostToolUse`) still need the grouped matcher form (see [`antigravity-cli.md`](antigravity-cli.md)). The helper maps `agy` names to the shared names (`PreInvocation` to a prompt submit, `PostInvocation` to a tool end).
- `Stop` reasons: `NO_TOOL_CALL`, `TERMINAL_STEP_TYPE`, `INJECTED_RESPONSE`, `TERMINAL_CUSTOM_HOOK` end a turn normally. `USER_CANCELED` is an interrupt. Every other reason is a failed turn. The prompt text, `transcriptPath` (used for one test only), `modelName`, `error` and `toolCall.args` are never copied.
- The same global hooks file is read by the Antigravity desktop app and the editor plugin. The helper refuses an event whose `transcriptPath` has no `antigravity-cli` component.
- The helper prints `{}` at once, before it reads standard input (`agy` needs a JSON object from every hook). Since 2026-11-30 the `Stop` entry is the one exception: it runs with `--message-note`, reads the event first, and prints `{}` or a one-shot continue object that tells `agy` Ensemble messages wait; its alarm handler prints `{}`. An older `Stop` entry without the flag reads as outdated (`AgentHookActivityState.outdated`) and the Agents pane offers Update. See [`antigravity-message-delivery.md`](antigravity-message-delivery.md).
- The helper honours `RAFU_AGENT_EVENTS_IGNORE=1` and writes no event. The hidden usage run (`agy -p /usage`, [`0051`](../decisions/0051-hidden-antigravity-usage-run.md)) sets it, so that run never makes a session row.
- A session ends by **process exit**. `agy` has no session-end event, so the app watches the process.
- An OSC 7501 handler reads the terminal status sequence ([`antigravity-cli.md`](antigravity-cli.md), "OSC 7501"). The `msg` field can hold the agent's answer text, so it must not be logged or kept.
- `CanvasAgentRequest.offersCancel` (default `true`, decoded with `decodeIfPresent`) lets a request leave out the Cancel choice. The handoff gives the field only; which requests set it to `false` is not stated.

### The Ensemble bridge

- **Global entry after Connect.** `agy` 1.5.20 has no per-start tool server, so Settings writes one entry (`rafu`, or `rafu-lightning` for Rafu Lightning) into `~/.gemini/config/mcp_config.json` after a reviewed Connect: `{"args": ["_canvas-mcp", "agy"], "command": "<path to the rafu program>"}`. No `env` block and no token. A backup is saved first; the write is refused when the file changed after the review.
- **The server is inert unless three gates hold:** `RAFU_CANVAS_TOKEN` and `RAFU_CANVAS_SOCKET` are present, `RAFU_CANVAS_AGY=1` (set only by Rafu's own `agy` wrapper for an interactive start), and `RAFU_CANVAS_BRIDGE_CLI` is the same executable as the running one. So the release entry does nothing in a Rafu Lightning terminal, and an `agy` outside Rafu sees a server with no tools.
- **The rafu path** comes from `_NSGetExecutablePath` (`AntigravityToolServerConfiguration.currentExecutablePath`), not from `argv[0]`. See [`cli-app-location.md`](cli-app-location.md).
- **Permission rules.** The wrapper passes `--settings` with `{"permissions":{"allow":["mcp(<entry>/<tool>)", ...]}}` for each Rafu tool. The constant `AntigravityToolServerConfiguration.sendsPermissionRules` is `true`. It is UNVERIFIED that these rules remove `agy`'s question (hand test T-A1). If the test fails, set the constant to `false`; `agy` then asks for each Rafu tool in the terminal. Rafu never writes `agy`'s settings file.
- **Heartbeat.** The bridge has a `heartbeat` operation for `agy` (the handoff gives the name only). It keeps the route fresh and never takes a message.
- **Messages that wait (2026-11-30).** The bridge counts the deliverable messages of each `agy` terminal (`antigravityWaiting`, a count only) and keeps one empty marker file for it, which the `Stop` hook deletes once to tell `agy`. The node badge, "Deliver", the opt-in typed line and an Up next notice read the count. See [`antigravity-message-delivery.md`](antigravity-message-delivery.md).
- **Permission rules, update.** Hand check P1 (2026-11-30): the `--settings` allow rule removed the dialog for `receive_messages`.
- **Configure.** Effort changes in place (`/effort <level>`). A model change goes by resume (`/exit`, then `agy --conversation=<id> --model <slug>`), because the `/model` picker needs arrow keys.
- **MCP instructions are limited to 4,000 bytes** for `agy`.
- **Option table.** `agy` differs from Claude Code and Codex: `-c` takes **no value** (it is not "config"), and `-p` is **print** mode. Do not copy an option vector from another adapter.

### Logo

- The official Antigravity logo is the `antigravity` slug of `@lobehub/icons-static-svg` 1.94.0, vendored as `Resources/FileIcons/agent-antigravity.svg` (see [`agent-icon-assets.md`](agent-icon-assets.md)). It replaces the placeholder.

### Settings agent table

- A height fix was made for the agent table in Settings: its rows are about 32 pt each. The handoff does not state the old fault.

## Why it matters

- A global entry is a lasting change in a vendor folder shared with other Antigravity surfaces. The three gates keep it from doing anything outside Rafu's own terminals.
- A hook that prints nothing, or a slow hook, stops each `agy` turn. The immediate `{}` is a safety rule.

## Reproduction or evidence

- The facts come from the code on `main` and the coordinator's handoff of 2026-11-29. No live hand test result for the bridge is in the handoff.

## Verification

```bash
swift test --filter "AgentHook|Antigravity"
./script/test.sh --no-parallel
```

## Related code, ADRs, and phases

- [`antigravity-cli.md`](antigravity-cli.md), [`antigravity-folder-trust-answer.md`](antigravity-folder-trust-answer.md), [`agent-hooks-and-now-playing.md`](agent-hooks-and-now-playing.md).
- Decision: [`0050`](../decisions/0050-antigravity-as-a-supported-agent.md). Phase: [`ensemble-canvas.md`](../plans/phases/ensemble-canvas.md), status 2026-11-29.
