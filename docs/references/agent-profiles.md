# Agent profiles: more than one Claude Code or Codex account

- Applies to: `Sources/RafuCore/AgentProfiles/`, `Sources/RafuApp/AgentProfiles/`, `Sources/RafuCore/CanvasBridge/CanvasBridgeLaunch.swift` (the launcher question), `Sources/RafuApp/Canvas/Integration/CanvasAgentProfiles.swift` and `AgentProfileAssignmentStore.swift` (selections on the Ensemble).
- Last verified: 2026-11-29, macOS 27.2. Built and merged on `main`. Test counts for the profile packages alone are not in the handoff. The hand tests of the decision record about agent profiles ([`0053`](../decisions/0053-agent-profiles.md)) are still open (see "Open").

## Rule or observed behavior

### Profile core

- `AgentProfileKind` has two cases, `claude` and `codex`. Each has one folder variable (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`) and a fixed list of provider variables that a profile may remove from the agent's environment (`cleansProviderVariables`, default on). The folder variable of the other kind is never touched.
- The profile list is stored by `AgentProfileStore` under the user-defaults key `agents.profiles`. The value holds no credential. A later field decodes with `decodeIfPresent`, so an older stored list still loads.
- The folder text is the Keychain key of Claude Code, so Rafu expands a leading `~/` and removes end slashes and changes nothing else (no link is resolved).

### Status check (`AgentProfileChecker`)

- The check runs the CLI's status command with a bounded probe runner. Its environment holds only `PATH`, `HOME`, `USER`, `LOGNAME` and the one folder variable of the profile. Nothing else is inherited.
- `authOutcome` is not usable for the JSON status of Claude Code (`auth status --json`). The parser reads the JSON itself and keeps a value that cannot hold a token or an organisation id.
- A status command writes files into the profile folder (a lock file, a backup, a `tmp` folder). So a **missing folder is reported as "folder missing" without a run**: the command would make the folder and hide the fault.
- Output is read once, parsed, then dropped. It is never logged. Answers are cached in memory (10 minutes by default).

### Profiles in the Agents pane (moved from Settings, 2026-11-30)

The profile rows, status chips, lifecycle and the sign-in sheet moved from Settings to the Agents pane (the decision that agents live in the Agents pane, [`0054`](../decisions/0054-agents-and-their-setup-live-in-the-agents-pane.md); see [`agents-pane-and-connect.md`](agents-pane-and-connect.md)). Settings keeps the email switch. The profile rows also carry a play button that starts an Agent Terminal with the profile ([`agent-terminals.md`](agent-terminals.md), "Starting a profile in an Agent Terminal"), and the Add to Ensemble lists start a node with it (`CanvasAgentStartCatalog`). A start from the pane or the palette whose profile folder is missing stops with a message and never uses the default account.

- Lifecycle: create (Rafu makes the folder, or the user picks one), rename, remove (Rafu deletes only a folder it made, `createdByRafu`).
- Sign-in runs in a terminal sheet that starts the CLI's sign-in command **with no shell**. Its environment is `PATH` plus the one folder variable only. `TerminalHostView` is mounted inside the sheet. A respawn guard stops the sheet from starting the CLI a second time when the view is rebuilt.
- The sheet keeps the last text after the process ends (`keepsExitedContent`) and shows the exit status. SwiftTerm gives the raw wait status (`exit 3` arrives as 768), so the sheet decodes the low seven bits as a signal and the next byte as the exit code. See [`agent-terminals.md`](agent-terminals.md).

### Profiles on the Ensemble

- A launcher (the `rafu` wrapper that starts an agent in an Ensemble terminal) asks the app which profile the node uses. It waits 5 s and asks a second time (5 s each, two tries).- Two different refusal lines: "select a profile" (the app answered that the node needs a choice) and "Rafu did not answer. Start the agent again." (`CanvasBridgeLaunch.noAnswerNotice`; no answer after two tries). A start that fails is safe; a start on the wrong account is the failure the design prevents.
- The bridge register request has an `attached` flag (`CanvasBridgeProtocol`). The handoff gives the name only.
- Selections are in user defaults, key `ensemble.agentProfileAssignments`, **never in the board file** (a committed `.rafuensemble` would show account names). Three levels: node, board default, workspace default. The store holds ids only. A node entry is pruned when the board opens. Undo of a card change keeps the node's selection.
- A start across accounts always asks. This includes a start by voice, which has no session grant for it. A link between two terminals with different accounts is paused, and the link bar and the edge label say "Different accounts".
- **Known limit:** "Different accounts" is evaluated again only after a selection change or after `terminal_create`. A change made some other way (for example a profile removed in Settings) is not seen until then.

### Icons

See [`agent-profile-icon-picker.md`](agent-profile-icon-picker.md).

## Why it matters

- A wrong account can send company data to a personal account. The launcher refusal, the cross-account question and the paused link each reduce that risk.
- The status command side effect (writes into the folder) is the reason for the missing-folder rule. Without it, a typo in a path makes a new empty account folder.

## Reproduction or evidence

- The facts above come from the code on `main` and the coordinator's handoff of 2026-11-29. No live hand test result is in the handoff.

## Verification

```bash
swift test --filter AgentProfile
./script/test.sh                 # parallel
./script/test.sh --no-parallel   # serial, the CI gate
```

## Open

- The hand tests H2 (path spelling with and without an end slash), H3 (Codex folder variable and Keychain store), H6 (gateway profile in a node), H9 (exit code of `claude auth login`), H10 (`authMethod` and `apiProvider` values), H11 (do the status commands need the network), H12 (Codex API key sign-in) are not done. Until H10 is done only the kind words "Subscription" and "ChatGPT" show. H10 is now partly done (2026-11-30, Claude Code 2.1.332): `claude auth status --json` gives `authMethod: "claude.ai"` for a subscription sign-in (personal Max and organisation enterprise) and `"api_key"` for a Console sign-in; `apiProvider` is `"firstParty"` for all three. Rafu first expected `"oauth"`, so no Claude profile got the "Subscription" kind word and Settings ▸ Usage offered no Connect. Rafu now accepts `"claude.ai"` and keeps `"oauth"` for older versions (`AgentProfileStatus.claude`, test "Claude Code 2.1.332 reports a subscription as claude.ai and Console as api_key").
- Usage for each profile is built (2026-11-30). Its rules are in [`usage-provider-contract.md`](usage-provider-contract.md) (rule 14) and [`claude-keychain-usage-credential.md`](claude-keychain-usage-credential.md) (the profile Keychain name and credential files). Per-profile Connect needs a subscription (Claude Code) or ChatGPT (Codex) sign-in; Console and gateway profiles get no Connect.

## Related code, ADRs, and phases

- Decisions: [`0053-agent-profiles.md`](../decisions/0053-agent-profiles.md), [`0054`](../decisions/0054-agents-and-their-setup-live-in-the-agents-pane.md) (Agents pane). Phase: [`ensemble-canvas.md`](../plans/phases/ensemble-canvas.md), status 2026-11-29 (agent profiles). There is no separate phase document for profiles.
- [`agent-terminals.md`](agent-terminals.md), [`canvas-live-sessions.md`](canvas-live-sessions.md).
