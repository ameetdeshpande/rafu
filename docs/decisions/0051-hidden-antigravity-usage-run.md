# ADR 0051: A hidden `agy -p /usage` run for the Antigravity usage card

- **Status:** Accepted (2026-11-29) on the user's direction. Built on `main` before this record (merge `82999e76`;
  `Sources/RafuApp/Usage/Providers/AntigravityCLIUsageStrategy.swift`). Test counts for this package alone were not
  supplied to the documentor. Open hand tests are listed in "Open".
- **Date:** 2026-11-29
- **Related:** the decision about usage tracking and network consent
  ([`0017-usage-provider-trust-transition.md`](0017-usage-provider-trust-transition.md)), the decision about a meeting
  agent with no visible terminal ([`0046-meeting-agent-without-visible-terminal.md`](0046-meeting-agent-without-visible-terminal.md),
  decision 10: "each other hidden process needs its own decision record"), the decision about Antigravity as a
  supported agent ([`0050-antigravity-as-a-supported-agent.md`](0050-antigravity-as-a-supported-agent.md)),
  [`usage-provider-contract.md`](../references/usage-provider-contract.md),
  [`antigravity-cli.md`](../references/antigravity-cli.md).

## Context

The Antigravity usage card reads the token of the Antigravity desktop app from its `state.vscdb`. A user who has only
the command line program has no such file. The program keeps its token in the macOS Keychain.

`agy -p /usage` exits 0 and prints four lines, tab-separated (CHECKED by the coordinator, `agy` 1.5.20, macOS 27.2):
`<model group>` TAB `<Weekly|Five Hour> Limit Remaining` TAB `<N>%` TAB `<ISO-8601 reset time>`. The groups are
"Gemini Models" and "Claude and GPT models". A reset time can be `1970-01-01T00:00:00Z`: no reset is known.

Rafu starts processes only in visible terminals. The exceptions before this record are the hidden meeting agent, its
probe and its summary run.

Measured on this Mac (handoff of 2026-11-29): a run makes **no conversation record**. Each run writes about 14 KB of
log and about 400 B of one file in `~/.gemini/antigravity-cli`. A run takes about 10 s.

## Decision

1. **One more narrow exception.** When the Antigravity usage provider is on, Rafu may run `agy -p /usage` with no
   terminal on the usage refresh. This record permits this command and no other.
2. **Opt-in.** The provider stays off by default. Its disclosure text says: "Runs `agy -p /usage` in the background to
   read your remaining quota. No prompt or file is sent by Rafu." The existing Connect is the consent. Connect checks
   only that `agy` is there and starts no process.
3. **The run is fixed.** The executable is found as a regular executable file in the curated search path, in order,
   after links resolve (the user's shell `PATH` is never read; no shell, no `which`). Arguments are exactly
   `["-p", "/usage"]`. Standard input is `/dev/null`. The working folder is one fixed, private, empty folder of Rafu,
   `<temporary folder>/AntigravityUsageRun-<app variant>/`, mode 0700, checked to be empty at each start (never a
   workspace). The environment has the four keys of each hidden agent run (`PATH`, `HOME`, `USER`, `LOGNAME`) plus the
   marker `RAFU_AGENT_EVENTS_IGNORE=1`, which tells Rafu's own hook helper to do nothing for this run. No user text,
   no file, no `RAFU_CANVAS_*` value and no Rafu-held credential goes to the process.
4. **Bounds.** Time limit 15 s; output limit 4 KB; one run at a time; at most one start in 5 minutes (a call inside
   that floor gets the result of the last run); the release app and Rafu Lightning each have their own gate. Rafu
   ends the process group on a timeout, on cancellation, and when the app quits.
5. **Strict parse.** A line counts only with exactly four fields, a known limit name, a percent from 0 to 100 and a
   date that parses. Used = 100 − remaining. The epoch date means "no reset time". Any other output gives "could not
   read usage" and keeps the last good value as stale. Model group names are shown as labels and are cleaned.
6. **Order of sources.** The desktop-app token strategy stays first. The hidden run is the second strategy, used
   when the first has no credential.
7. **Nothing is logged** but the result state (ok, failed, timeout, bad output, start failed, cancelled) and the exit
   code.

## Alternatives considered

- **A local estimate from transcript token counts.** Not chosen by the user: it is not the quota.
- **Read the token from the Keychain and call the quota endpoint** (as the Claude usage card does). Rejected: a
  Keychain prompt, a new credential read, and an endpoint that is not public.
- **Run the command in a visible terminal.** Rejected: a terminal that opens on a timer is worse for the user.
- **Read `/usage` from a running `agy` session.** Rejected: it would type into the user's conversation.

## Consequences

- A second kind of hidden process exists. It carries no private text, which makes it lower risk than the meeting agent.
- Each run leaves about 14 KB of log and about 400 B of one file in `~/.gemini/antigravity-cli` (measured). At the
  5-minute floor this is the upper rate. The run makes no conversation record, so Agent History needs no hiding rule
  for it.
- The 15 s limit is above the measured time of about 10 s, so a slow run can still time out and show "could not read
  usage".
- A print-mode run loads the user's global hooks, tool servers and plugins (CHECKED for hooks and tool servers in a
  workspace; the global case follows the same code path, UNVERIFIED). Each refresh can then start the user's
  tool-server processes and run the user's `SessionStart` hook. No flag turns this off. When the activity hooks of
  the decision about Antigravity (0050) are built, the helper must obey the marker key, or Up next shows a ghost
  session. Today the helper does not read the marker and no Rafu `agy` hook exists, so no ghost session can occur yet.
- The output form is not a documented contract. A change gives "could not read usage", never a wrong number.

## Open

- Not in the handoff: whether the run makes a model call or costs quota (it must not; hand test T-B5), the output
  and exit code when signed out (T-B4), which hooks run in a print-mode run with a global hook (T-B2), and whether
  print mode stops for folder trust in the private folder (T-B3).

## Revisit trigger

A documented quota file or command with a machine form (`--output-format json` for `/usage`), a flag that turns off
hooks and tool servers, a conversation record that appears for each run, or a user report that the background run is
a surprise.

## Related paths

`Sources/RafuApp/Usage/Providers/AntigravityCLIUsageStrategy.swift`, `Sources/RafuApp/Usage/Providers/AntigravityProvider.swift`,
`Sources/RafuApp/Usage/UsageRefreshSchedule.swift`.
