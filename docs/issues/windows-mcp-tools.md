# Rafu MCP tools on Windows and macOS

**Windows exposes five messaging tools. macOS exposes 28 tools.** An agent on Windows can exchange messages with a linked terminal. It cannot use Rafu MCP to inspect or change an Ensemble, start a terminal, configure an agent, export a diagram or read a meeting. The desktop interface provides some of these actions separately.

This review compares the [Windows 0.2.4 server](../../windows/src/links/transport.rs#L39-L65) with the [macOS server](../../Sources/RafuCore/CanvasBridge/CanvasBridgeMCPServer.swift#L606-L648) in this source tree. Counts use distinct names in `tools/list`. They exclude protocol methods, notifications, voice commands and internal approval operations.

| Comparison | Count | What the client sees |
| --- | ---: | --- |
| macOS | 28 | 3 messaging tools and 25 other tools |
| Windows | 5 | 5 messaging tools |
| Same name on both | 2 | `list_connections` and `send_message`. Only the first accepts the same input. Both return different data. |
| macOS only | 26 | `receive_messages` and the [25 other tools](#the-25-macos-tools-absent-from-windows) |
| Windows only | 3 | `receive_message`, `ack_message`, `message_status` |

## Check a missing server or a Claude startup warning

Claude Code can show **“server:rafu · no MCP server configured with that name”** even when Rafu works. The [macOS investigation of Claude Code 2.1.302](../references/canvas-live-sessions.md#L385-L416) found that the warning checks saved configuration scopes and skips the server supplied at launch with `--mcp-config`. Channel registration has separate checks. See also the [Claude Code warning report](https://github.com/anthropics/claude-code/issues/100865).

1. In Windows 0.2.4, open **Agents** with **Ctrl+5**. Select **Prepare Claude Code, Codex and Grok Build for Rafu MCP** before starting new interactive terminals. Select **Wake Claude on receipt** only if you want approved messages to start Claude turns that may incur charges. Review channel, trust and tool prompts in the CLI.
2. In the affected Claude terminal, check `/mcp` for `rafu`. Ask Claude to call `list_connections`. A result with a `self` ID and empty `peers` means the server works and there is no connected peer. Do not change user or project configuration to hide the warning.
3. Open **Terminals** with **Ctrl+4**. **Waiting for MCP** means there is no attached client ID. **MCP connecting** means a helper connected and discovery is incomplete. **MCP · inbox only** and **MCP · wake requested** both mean that the client initialized the server and listed its tools. Only the latter requests notifications. Neither proves Claude accepted the channel.
4. Connect the two ready terminals using **Links**. A visual arrow alone cannot carry a message. To check automatic wake, send a fresh message to an idle Claude recipient. Approve it in **Ask** mode. Leave the recipient idle. **Delivered** means the client fetched and acknowledged the message. A separate reply shows that the agent responded. For inbox-only sessions, ask the recipient to fetch and acknowledge the message manually.

If Claude diagnostics are already enabled, the line `MCP server "rafu": Channel notifications registered` confirms registration. A `Channel notifications skipped:` line gives a reason for refusal. Keep message bodies private.

**Windows 11 VM observation on 0.2.3.** The warning appeared during a test with two signed-in Claude Code 2.1.356 terminals. The user accepted both channel prompts. The tester selected **Allow**. Builder retried the same send with the same key and got message ID 3 both times. The idle Reviewer woke, acknowledged 3 and replied with message 4 using `reply_to: 3`. The idle Builder woke and acknowledged 4. Both records showed **Delivered**. No reply loop followed. This check covered Claude on [0.2.3](windows-0.2.3-qa.md). It does not verify 0.2.4 or any other CLI.

## Which terminals get Rafu MCP?

| CLI | Windows 0.2.4 | macOS |
| --- | --- | --- |
| Claude Code | A launch argument supplies the server. Optional development channel for wake. The user answers prompts. | A launch wrapper supplies the server and channel. A setting can confirm the [specific channel prompt under Allow](../references/canvas-live-sessions.md#L452-L469). |
| Codex | A per-process `-c` setting supplies the server. Manual inbox pickup. | A [private app server](../references/canvas-live-sessions.md#L29-L43) queues messages for the same conversation after the active turn. Wake from idle is unverified. |
| Grok Build | Experimental. Each prepared role gets a [temporary agent definition](../../windows/src/links/grok.rs) outside the project. It contains no credentials. The [Windows 11 retest](windows-0.2.4-qa.md) confirmed both selected models started, but neither signed-in Grok 2.0.31 session listed `rafu`. No live connection or wake. | No Grok bridge in this catalog. |
| Antigravity | No Rafu MCP integration. | Requires the [user's global tool connection](../references/antigravity-activity-and-bridge.md). Outside a valid Ensemble session the server lists zero tools. |
| Cursor CLI | Terminal launch only. Select **Cursor CLI** again for a legacy Cursor role and save the lineup. | A terminal can start `cursor-agent`. It receives no Rafu bridge. |

Windows adds the server only to supported interactive launches from Rafu. Typing a CLI name into an ordinary shell misses this step. Windows identifies a terminal client. Disconnect and start a fresh terminal before changing conversations. macOS also uses [shell wrappers and session identities](../references/canvas-live-sessions.md#L50-L78). Its live routes support [held messages during startup](../references/canvas-live-sessions.md#L1004-L1025) and unique peer mentions. Windows needs an attached peer and a numeric ID.

## Messaging

All inputs are JSON objects. A question mark marks an optional field. On macOS, peer IDs are strings. On Windows, peer and message IDs are unsigned integers for the current session.

| Tool | macOS arguments and effect | Windows arguments and effect |
| --- | --- | --- |
| `list_connections` | `{}` returns peer IDs, titles, kinds and connection state. Optional fields include provider, mention, profile, link state and reason, pending count and last delivery failure. | `{}` returns `self`, `control` and linked `peers`. Each peer has `id` and `label`. |
| `send_message` | `destination, text`. Use a peer ID or a unique listed `@mention`. Duplicate names require the ID. The text limit is 16 KiB. A live route can hold a message for a starting peer. A queued message does not prove that the peer read it. | `to, key, text, reply_to?`. Use a linked peer ID and a retry key of 1–80 bytes. Text must contain 1–4,096 bytes and cannot be blank. A reply must refer to a delivered message from that peer. Returns message status. |
| `receive_messages` | `{}`. Claude Code can read waiting messages. Antigravity gets one framed message per call. Codex gets a fixed notice because its messages arrive as new turns when the current turn ends. | Absent. Calling the plural name fails. |
| `receive_message` | Absent. | `id?` returns the oldest approved message with its text, or `null`. A supplied ID must match that message. The same item remains available until acknowledgement or expiry. |
| `ack_message` | Absent. | `id` confirms a fetched item for its recipient, sets `Delivered`, clears the text and permits the next notice. A repeat acknowledgement of a delivered item succeeds. |
| `message_status` | Absent. | `id` returns the sender's record with `id`, `from`, `to`, `reply_to`, `state` and `failure`. No message text. |

The two receive names are separate protocols. Renaming the call alone loses the Windows acknowledgement step. The Windows `message_status` tracks delivery. The macOS `action_status` tracks a user approval for an Ensemble action. Neither accepts the other's IDs.

### Windows session and permission checks

- Each Ensemble has its own broker. The saved board keeps link names, endpoints and link type. Reopening it leaves processes stopped. Start the sessions and connect them again. Permissions and message history apply only to the open Ensemble.
- **Ask** is the default. New sends wait for review. **Off** blocks new sends and fails pending or approved items. **Allow** usually approves sends directly. After a channel notice, only the first direct reply to a delivered request can pass automatically from that awakened client. Other sends require review.
- The five states are `Pending`, `Approved`, `Delivered`, `Denied` and `Failed`. The broker fails active items after 120 seconds or when a link closes. It retains up to 256 records and permits up to 16 active items per recipient. Reuse of a sender's key for the same recipient returns the original status. Reuse for a different recipient fails.
- Claude receives only a notice with an ID and instructions. It must fetch and acknowledge that item. Windows 0.2.4 passes `--mcp-config=<JSON>` as one argument before the optional `--dangerously-load-development-channels=server:rafu` argument. The startup warning can still appear.
- Windows advertises MCP `2025-06-18`. Its schemas omit `additionalProperties: false` and read-only hints. A request line is limited to 16 KiB including the newline. macOS advertises `2025-11-25` and limits frames to 64 KiB. Its input schemas prohibit extra top-level arguments. The 25-tool parser also rejects unknown keys at runtime.

Sources include the [Windows launcher](../../windows/src/main.rs#L512-L544), [MCP schemas and channel registration](../../windows/src/links/transport.rs#L9-L246), [message checks and status](../../windows/src/links.rs), [macOS messaging schemas](../../Sources/RafuCore/CanvasBridge/CanvasBridgeMCPServer.swift#L606-L648), [provider-specific delivery](../../Sources/RafuCore/CanvasBridge/CanvasBridgeMCPServer.swift#L211-L362), [peer fields](../../Sources/RafuCore/CanvasBridge/CanvasBridgeProtocol.swift#L138-L179) and [live routing](../../Sources/RafuApp/Canvas/Integration/CanvasLiveBridge.swift#L759-L857).

## The 25 macOS tools absent from Windows

Each row gives the top-level arguments in the macOS schema. `placement` abbreviates the three optional fields `near`, `x` and `y`. It is not a JSON key. IDs are UUID strings except meeting turn cursors and local diagram IDs. Coordinates, dimensions, scale and seconds are numbers. Offsets, lengths, limits and frame rates are integers. `link`, `queue` and `reset` are booleans. `command` and `member_ids` are arrays of strings. A `spec` is an object. Other fields are strings.

| Tool | Arguments | Permission | Effect and additional checks |
| --- | --- | --- | --- |
| `ensemble_describe` | `{}` | Read | Lists nodes, edges, caller ID, profile names and Agent control. |
| `note_read` | `node_id, offset?, length?` | Read | Reads Markdown in pages of up to 4,000 Unicode scalars. |
| `note_write` | `node_id, text, mode, heading?` | Edit | Appends, prepends or replaces text. `insert_after_heading` requires a heading. The note limit is 64 KiB. |
| `note_create` | `title, markdown?, placement` | Edit | Adds a Markdown note through the same handler as `node_create` with kind `note`. That form uses `text`. |
| `node_create` | `kind, title?, text?, path?, url?, shape?, width?, height?, pack_id?, icon_id?, label?, member_ids?, placement` | Edit | Creates a note, stopped terminal, file, image, web page, Mermaid diagram, shape, text, service icon or frame. Files and images require workspace paths. Web pages require local URLs. Icons require both IDs. Frames require titles. |
| `node_update` | `node_id, title?, x?, y?, width?, height?` | Edit | Changes at least one field. Moving a frame moves its members. |
| `node_remove` | `node_id` | Sensitive | Removes the node and its edges. Removing a terminal stops its process. |
| `terminal_create` | `title?, cwd?, agent?, command?, prompt?, link?, model?, effort?, access?, profile?, placement` | Edit or sensitive | Adds a stopped terminal. Supplying either an agent or a command requests a start and is sensitive. The two fields are mutually exclusive. With `link` true the app tries to create and activate a message link. |
| `terminal_start` | `node_id` | Sensitive | Starts a stopped shell and submits queued input. Check the returned `running` or `stopped` state. |
| `terminal_send` | `node_id, text?, command?` | Sensitive or linked message | Requires exactly one input. Text can use a live link. Direct terminal input requires a terminal the caller created. Text requires a known agent. |
| `edge_create` | `from, to, kind, label?` | Edit | Adds a visual `relationship` or a paused `message` link between two terminals. Returns the existing edge for a duplicate of the same kind. |
| `edge_remove` | `edge_id` | Sensitive | Removes a link. |
| `link_set_state` | `edge_id, state` | Edit | Sets a message link to `live` or `paused`. |
| `mermaid_set` | `node_id, source` | Edit | Replaces a Mermaid node's source. |
| `action_status` | `request_id` | Read | Returns a pending approval or its result to the original caller. |
| `icon_search` | `query, limit?` | Read | Searches icon packs for IDs and labels. Limit 1–50, default 20. |
| `frame_create` | `title, member_ids` | Edit | Groups 1–100 nodes in a frame. Shares the frame handler with `node_create`. |
| `export` | `format, target?, frame_id?, scale?, seconds?, fps?` | Sensitive | Writes PNG, PDF or GIF to the workspace exports folder. Targets the board, selection or specified frame. Scale applies to PNG. Duration and frame rate apply to GIF. |
| `diagram_build` | `spec, placement` | Edit | Lays out 1–40 nodes and up to 80 edges. The spec requires `nodes` and can include `edges`, `frame` and `direction`. |
| `view_render` | `spec, title?, placement` | Edit | Creates a native view. The spec requires `root` and `elements` and can include `state`. |
| `view_update` | `node_id, spec?, patches?, reset?` | Edit | Requires exactly one of a replacement spec, JSON Lines patches or `reset` true. View input is limited to 48 KiB per call. |
| `agent_configure` | `node_id, model?, effort?, mode?, strategy?, queue?` | Sensitive | Changes at least one of model, effort or mode in a terminal the caller created. Supports `in_place` or `resume` where available. Can wait for a busy agent. |
| `meeting_access` | `{}` | Read | Reports the meeting permission switch. |
| `meeting_search` | `query?, limit?` | Read with meeting access | Lists recent meetings or searches ready meetings. Limit 1–20, default 10. |
| `meeting_read` | `meeting_id, after?, limit?` | Read with meeting access | Reads a page of turns. Pass `next_after` as `after` for the next page. Limit 1–40, default 40. |

### macOS permission and launch checks

- Seven of the 25 are reads. They need no Ensemble approval. The separate meeting switch defaults to off. Rafu checks it on every meeting call. With access off, search and read reveal no meeting data. The server also marks `list_connections` read-only, for eight read-only hints in total.
- For changes, the Ensemble must be open. Each caller can request up to 30 changes per 60 seconds. **Off** denies changes. **Ask** prompts for edits and sensitive actions. An **Always** grant covers one edit tool on that Ensemble during the session. Sensitive actions cannot use that grant. **Allow** skips ordinary prompts. A pending call returns `pending_approval` and a `request_id`.
- Starting on another account or resuming an agent for a configuration change always requires approval. Codex full access also requires a separate setting and explicit approval. A live route permits `terminal_send` text without another prompt in **Ask**. Direct `send_message` uses the live route checks separately from the Ensemble action policy.
- The server supports Claude Code, Codex and Antigravity. Antigravity requires the user's tool connection. The inert server outside an Ensemble lists zero tools. The launch schema has ten agent names for eight executables. `cursor` and `cursor-agent` both select `cursor-agent`. `agy` and `antigravity` both select `agy`. The other names are `claude`, `codex`, `opencode`, `gemini`, `kimi` and `cline`. These aliases do not add MCP tools.
- Claude Code, Codex and Antigravity accept an initial prompt, model and supported effort. Profiles apply to Claude Code and Codex. The access option applies to Codex. A command accepts up to 32 arguments, 1,024 bytes each and 4,096 bytes for the line. A launch prompt fits one argument. Terminal input text is limited to 4,096 bytes.

The [Swift registry and schemas](../../Sources/RafuCore/CanvasBridge/CanvasAgentTools.swift#L1438-L1854) use the [tool names](../../Sources/RafuCore/CanvasBridge/CanvasAgentTools.swift#L107-L133), [risk rules](../../Sources/RafuCore/CanvasBridge/CanvasAgentTools.swift#L294-L324), [argument validation](../../Sources/RafuCore/CanvasBridge/CanvasAgentTools.swift#L400-L857), [CLI aliases](../../Sources/RafuCore/CanvasBridge/CanvasAgentTools.swift#L1126-L1166), [view schema](../../Sources/RafuCore/CanvasBridge/CanvasAgentViewVocabulary.swift#L10-L57) and [provider options](../../Sources/RafuCore/CanvasBridge/CanvasAgentConfigure.swift#L10-L106). The app applies [approval and dispatch checks](../../Sources/RafuApp/Canvas/Integration/CanvasAgentActions.swift#L219-L466), [terminal input checks](../../Sources/RafuApp/Canvas/Integration/CanvasAgentActions.swift#L1125-L1190) and [meeting access checks](../../Sources/RafuApp/Meetings/AgentTools/MeetingAgentToolService.swift#L40-L62).

## Verification boundary

The [macOS discovery test](../../Tests/RafuCoreTests/CanvasBridgeTests.swift#L572-L581) checks that discovery includes the three messaging tools and the Swift catalog. The [Windows discovery test](../../windows/src/links/transport.rs#L442-L464) checks for exactly five tools. The [three-role test](../../windows/src/links/transport.rs#L685-L750) uses controlled clients with one channel and two manual inboxes. It checks the broker, retry keys, acknowledgements and disconnection. It cannot establish signed-in provider support. The Claude wake observation above came from the [0.2.3 VM test](windows-0.2.3-vm-regression.md). See the [0.2.4 message records and follow-up checks](windows-0.2.4-qa.md). No new macOS desktop session was run for this source review.
