# ADR 0053: Agent profiles: more than one Claude Code or Codex account

- **Status:** Accepted (2026-11-29) on the user's direction. The user accepted each advisor recommendation in the
  profiles plan. **Built on `main` (2026-11-29):** the profile core, the icon picker, profile lifecycle and sign-in in
  Settings, and profiles on the Ensemble (launcher question, selections, cross-account ask, link pause); see
  [`agent-profiles.md`](../references/agent-profiles.md). **Built later (2026-11-30):** usage for each profile (see the
  amendments in the usage decisions, 0017 and 0027), the start of a profile in an Agent Terminal (decision 22 below),
  and the move of the profile rows, status and sign-in sheet from Settings to the Agents pane (the decision that
  agents and their setup live in the Agents pane, [`0054`](0054-agents-and-their-setup-live-in-the-agents-pane.md)).
  The open hand tests are listed in "Open".
- **Date:** 2026-11-29
- **Amends in words:** the Ensemble phase rule that `ANTHROPIC_*`, `CLAUDE_CODE_USE_BEDROCK` and `CLAUDE_CONFIG_DIR`
  always reach the child process of an Ensemble terminal
  ([`ensemble-canvas.md`](../plans/phases/ensemble-canvas.md)). New rule: they reach the child **unless the node has
  a profile**.
- **Related:** the decision about the embedded terminal ([`0004-embedded-terminal.md`](0004-embedded-terminal.md)),
  the decision about live session links on the board ([`0026-canvas-live-session-links.md`](0026-canvas-live-session-links.md)),
  the decision about Full access agents in Ensemble terminals
  ([`0041-full-access-agents-in-ensemble-terminals.md`](0041-full-access-agents-in-ensemble-terminals.md)), the
  decisions about usage network consent ([`0017-usage-provider-trust-transition.md`](0017-usage-provider-trust-transition.md))
  and connected usage refresh ([`0027-connected-usage-refresh.md`](0027-connected-usage-refresh.md); both have an
  amendment of the same date for accounts). A reference note is written with the first build package.

## Context

People use two or more Claude Code or Codex accounts on one Mac, for example a personal subscription and a company
gateway. They make a second configuration folder (for example `~/.claude-personal`) and a launcher script that sets
`CLAUDE_CONFIG_DIR`, removes `ANTHROPIC_BASE_URL`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_API_KEY` and
`CLAUDE_CODE_USE_BEDROCK`, and runs `claude`. The user asked on 2026-11-28 to select the account of an agent on the
Ensemble board and through `terminal_create`, and on 2026-11-29 for an icon picker, usage for each account and usage
rings in the terminal title bar.

Three facts make this small for Ensemble terminals. Rafu gives its tool server on each launch and writes no entry in
a configuration folder. A hook event finds its terminal by the process parent chain, not by the folder. The launcher
already asks the app for node state at agent start (the Full access grant).

Two facts make it a risk. With `CLAUDE_CONFIG_DIR` set, Claude Code uses another Keychain item (the service name ends
with 8 hex characters of the SHA-256 of the folder text; read from the code of Claude Code 2.1.332, no Keychain item
was read), so the folder text decides the account. And a variable such as `ANTHROPIC_BASE_URL` in the shell can send a
"Personal" node to the company gateway while the badge says "Personal".

## Decision

1. **A profile is a folder and a fixed remove list.** The record holds: id, agent kind (Claude Code or Codex), name
   (1 to 40 characters, unique for the kind without regard to case), the folder text, the switch "Remove API key and
   gateway variables" (on by default), an icon, the expected sign-in kind (optional) and "Rafu made the folder". It
   holds no secret. It is stored in `UserDefaults` (key `agents.profiles`), at most 16 profiles.
2. **Rafu sets one variable and removes a fixed list.** `CLAUDE_CONFIG_DIR` or `CODEX_HOME` is set to the folder
   text. With the switch on, Rafu removes for Claude Code `ANTHROPIC_BASE_URL`, `ANTHROPIC_AUTH_TOKEN`,
   `ANTHROPIC_API_KEY`, `CLAUDE_CODE_USE_BEDROCK`, `CLAUDE_CODE_USE_VERTEX`, `CLAUDE_CODE_OAUTH_TOKEN`, and for Codex
   `OPENAI_API_KEY`, `CODEX_API_KEY`, `OPENAI_BASE_URL`. No other variable can be set, so a profile cannot hold a key.
   The user cannot add names to the list in this version.
3. **Default is not a profile.** Default sets nothing and removes nothing. A folder equal to `~/.claude` or
   `~/.codex` is refused, because a set variable is not the same as no variable for the Keychain item.
4. **The folder text is kept as given.** `~/` is expanded once and end slashes are removed. Rafu resolves no link.
   The folder must exist, must not be in a workspace, must not be `/` or the home folder.
5. **No launcher script in the model.** Rafu does not run the user's launcher. The user's launchers still work when
   typed by hand.
6. **The profile is applied in the launcher, at the last step before the agent starts.** The launcher asks the app
   over the terminal's private token (operation `agent_profile`) and applies the answer before the test "does this
   command attach the bridge", so `claude auth login`, `claude -p` and `codex login` in a node use the node's
   account. The typed line and the PTY environment do not change.
7. **Fail closed.** If the node names a profile that is not there, or its folder is missing, or the launcher cannot
   get an answer (one retry), no agent starts. The launcher prints one line with no path and no token and returns
   127. Rafu never falls back to the default account. Cost: each agent start in an Ensemble terminal needs one more
   local round trip, also for a user with no profile.
8. **The node's profile wins** over a `CLAUDE_CONFIG_DIR` that a hand-typed launcher set; the launcher prints
   "Rafu: This node uses the profile <name>."
9. **The selection is local.** A board file can be committed, so it never holds a profile name or id. The selection
   is in Rafu's app data, keyed by workspace, board, node and agent kind (at most 4,096 entries). Order: the node's
   selection, then the board default, then the workspace default, then Default.
10. **An agent that starts a peer.** `terminal_create` takes an optional `profile` (a name). With no `profile` the
    new agent of the same kind gets the caller's profile; a peer of the other kind gets its defaults. **A different
    account always asks the user, also when Agent control is Allow**, and the question names the profile. With
    Agent control Off the call is refused. `agent_configure` does not change a profile.
11. **What agents see.** `ensemble_describe` and `list_connections` give profile names only. They never give a
    path, an email or an icon.
12. **Links between accounts.** When a profile change makes the two ends of a Live message link use different
    accounts of the same agent kind, Rafu sets the link to Paused and shows a notice with Resume. A link that a
    cross-account `terminal_create` made after the user's approval starts Live. A Claude Code to Codex link is not a
    different account in this sense.
13. **A running agent keeps its account.** A change while an agent runs applies at the next start ("Personal at
    next start"), or the user selects Restart Agent Now, which starts a new conversation. Rafu never resumes a
    session id in another profile.
14. **Create.** Rafu may make one empty folder with mode 0700 (default `~/.claude-<name>` or `~/.codex-<name>`), on
    a user action. Rafu copies no settings, no skills and no credential, and edits no shell file.
15. **Sign in.** (Since 2026-11-30 the sheet opens from the Agents pane, not from Settings.) Rafu runs the CLI's own sign-in (`claude auth login` with `--claudeai`, `--console` or `--sso`;
    `codex login`, also with `--device-auth`) in a **visible terminal in a Settings sheet**, only on a user action,
    with an executable and an argument array, the small Agent Terminal environment plus the one folder variable,
    and an empty temporary working folder. Rafu does not read the terminal text and does not type into it. This is
    a new place where a visible process starts with no workspace; it keeps the rules of the decision about the
    embedded terminal (0004): explicit start, no automatic command, no restoration. Sign out runs `claude auth
    logout` or `codex logout` in the same sheet. Rafu deletes no Keychain item and no `auth.json`.
16. **Codex API key.** Rafu has no field for a key and does not start `codex login --with-api-key` until the hand
    test about the Codex API key sign-in (H12) is done. The sheet gives the command for the user's own terminal.
17. **Status check.** Rafu runs `claude auth status --json` or `codex login status` for a profile with no visible
    terminal: fixed arguments, the small environment plus the folder variable, 5 s, 16 KiB. Rafu already runs the
    same command for the default account. Rafu tests "the folder exists" itself first, because the CLI makes a
    missing folder. The check writes small state files into the profile folder (`.claude.json`, a lock, `backups/`;
    `tmp` for Codex); this is the CLI's own write and is accepted. The check runs on Check, when Settings ▸ Agents
    opens (for a result older than 10 minutes), after the sign-in sheet's process ends, and before a cross-account
    approval question. It never runs before each agent start and never on a timer. Results stay in memory.
18. **What Rafu reads from the status.** A fixed status word and a kind word. The account email shows only with the
    switch "Show the account email of each profile" (off by default), in the Settings row and on the cross-account
    approval card; it is read at each check, kept in memory only, and never written to `UserDefaults`, a log, a
    board file or agent-visible text. Rafu never keeps `orgId`, a token or the raw Codex line.
19. **Launcher scripts.** Rafu lists folder names `~/.claude-*` and `~/.codex-*` (names only). Only when the user
    selects Look for Launcher Scripts, Rafu reads at most 4 KiB of each `claude-*` or `codex-*` file in
    `~/.local/bin` and keeps three things: the folder text, the names after `unset`, and "the last command is
    `exec claude` or `exec codex` by name". It keeps and shows nothing else, and logs nothing.
20. **Icons.** A profile has an icon from a catalogue that ships with Rafu (about 240 SF Symbols and 200 emoji) and
    an optional colour (six theme colours or a custom colour). The colour is a second mark; the name always shows.
21. **Remove.** Rafu forgets the record. The folder and the sign-in stay. "Move the folder to the Trash" is offered
    only for a folder that Rafu made.
22. **What a profile does not change in this version**, and the Agents pane says so: activity hooks and Up next
    for that profile, Agent History, skills that Rafu installs, the Agent Terminal sheet, Meetings. Usage for each
    profile is built (see the amendments of the same date to the usage decisions, 0017 and 0027).
    **Amended 2026-11-30: a profile starts in an Agent Terminal.** The profile rows of the Agents pane and the command
    palette ("Agent Terminal: Claude Code · Personal") start an Agent Terminal with that profile. The environment adds
    only the one folder variable (`CLAUDE_CONFIG_DIR` or `CODEX_HOME`) and the remove list, through
    `AgentProfileEnvironment.apply`. A missing folder stops the start with a message and never falls back to the
    default account. The tab title is "Claude Code · Personal"; `TerminalProcessSpec.agentProfileName` holds the name
    only. The running row says "Activity and Up next use your default account." The Agent Terminal sheet still starts
    the default account.
23. **Antigravity has no profile.** `agy` has no configuration-folder variable (decision about Antigravity, 0050).

## Alternatives considered

- **Run the user's launcher script.** Rejected: Rafu cannot check a shell script; it can start `claude` by a full
  path with no Rafu tools, and its effect cannot be shown before an approval.
- **Set the variables in the PTY environment or in the typed line.** Rejected: the shell startup files run later
  and can set the variables again; a typed `env VAR=…` line shows a path and uses the 1,024-byte line limit.
- **Keep the selection in the board file.** Rejected: a committed board would show account names to other people.
- **Start on the default account when the launcher gets no answer.** Rejected: the wrong account is the failure to
  prevent; a start that fails is safe.
- **A free list of variables to set.** Rejected: a user would put an API key there and Rafu would keep a secret in
  `UserDefaults`.
- **Make profiles in Rafu's app data.** Rejected: the folder is the user's; other tools and launchers use it.

## Consequences

- A user with no profile sees one change: one more local round trip at agent start, and a refusal if it fails.
- Company data can still go to a personal account: a user can select each profile on each workspace. The badge,
  the approval question and the names in `ensemble_describe` reduce the risk. A list of permitted profiles for each
  workspace is not built.
- Known limit of the build: the "Different accounts" link check runs again only after a selection change or after
  `terminal_create` (see [`agent-profiles.md`](../references/agent-profiles.md)).
- A variable that Rafu does not know (a new one in a later CLI version) is not removed. The reference note lists the
  names and the CLI versions; check it at each CLI update.
- The Keychain service name rule is an internal detail of Claude Code and can change.
- The Meetings agent and each hidden run stay on the default account.

## Revisit trigger

A Claude Code or Codex release that changes the folder variables, the Keychain service name rule, the sign-in
commands or the status output; a hand test on path spelling (H2) showing that Claude Code makes the folder text
canonical (then decision 4 can relax); a request for a permitted-profile list for each workspace; a request for a
profile in the Meetings agent (needs its own record).

## Open

Hand tests of the profiles plan, all open: path spelling with and without an end slash (H2, decides decision 4), the
Codex folder variable and the Codex Keychain store (H3), a company gateway profile in a node (H6), the exit code of
`claude auth login` (H9), the values of `authMethod` and `apiProvider` for each sign-in kind (H10), whether the status
commands need the network (H11), and the Codex API key sign-in (H12). Until H10 is done, only the kind words
"Subscription" and "ChatGPT" show. Until H6 is done there is no "gateway not trusted" state.

## Related paths

`Sources/RafuCore/AgentProfiles/`, `Sources/RafuApp/AgentProfiles/`,
`Sources/RafuCore/CanvasBridge/CanvasBridgeLaunch.swift`, `Sources/RafuApp/Canvas/Integration/CanvasAgentProfiles.swift`.
All of these exist on `main` since 2026-11-29.
