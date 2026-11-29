# Agent Terminal launch contract

## Applies to

This note applies to the interactive Agent Terminal entry points introduced by
AT-01: the Terminals panel menu, New Agent Terminal sheet, app menu, command
palette, terminal-session identity, and Resources attribution. It does not
apply to Ensemble runs or adapter invocations used by the run engine.

## Last verified

- 2026-07-26
- Apple Swift 6.3.3 (`swiftlang-6.3.3.1.3`)
- macOS 26.5.2 (25F84), arm64
- Installed CLI versions are recorded in the probe table below.

## Rule

An Agent Terminal is the user's interactive vendor-CLI session, not an
Ensemble run:

- Spawn an absolute executable with an argument array; never use a shell
  command string.
- Give the child exactly one environment key, `PATH`.
- Start with `RafuConductorEnvironment.curatedPath`. Prepend the parent of the
  adapter-probed executable only when that directory is not already a complete
  PATH component.
- Never add `RAFU_HANDOFF`, `RAFU_RUN_DIR`, `RAFU_ENSEMBLE_TOKEN`, inherited
  credentials, or any other `RAFU_*` key.
- Never attach an output log. The session is interactive user activity, not
  reproducible run evidence.
- Emit a model flag only when the installed CLI's `--help` output verified the
  flag. A hypothesis launches bare and carries a visible verification note.
- Missing and known-unauthenticated CLIs remain visible but disabled with a
  textual reason. An adapter that reports auth as unknown remains launchable
  and lets its own CLI make the authoritative decision.
- The starting directory must resolve to the workspace root or a descendant.
  Resolving symlinks before the containment check prevents a link inside the
  workspace from escaping it.

The launch roster comes from `ConductorAdapterRegistry.all`; a second Agent
Terminal-specific discovery authority would drift from Settings and Ensemble.

## Interactive launch probe table

Each verified row below was checked from the named installed executable using
`--help` on 2026-07-26. “Bare” means no prompt or non-interactive command is
added; the process owns the existing SwiftTerm PTY.

| CLI | Installed version | Interactive argv after the executable | Model argv | Status and evidence |
|---|---:|---|---|---|
| Claude Code (`claude`) | 2.1.220 | `[]` | `["--model", "<model>"]` | **Verified** — help describes interactive use by default and `--model <model>`. |
| Codex (`codex`) | 0.145.0 | `[]` | `["--model", "<model>"]` | **Verified** — no subcommand opens the interactive UI; help lists `-m, --model <MODEL>`. |
| OpenCode (`opencode`) | 1.18.4 | `[]` | `["--model", "<model>"]` | **Verified** — `opencode [project]` starts the TUI in the current directory; help lists `-m, --model`. |
| Cline (`cline`) | 3.0.46 | `["--tui"]` | `["--model", "<model>"]` | **Verified** — help requires `-i, --tui` for the interactive TUI and lists `-m, --model <model-id>`. |
| Kimi CLI (`kimi`) | not installed | `[]` | omitted | **Hypothesis** — bare launch only. Run `kimi --help` after installing it before adding any model flag. |
| Gemini CLI (`gemini`) | 0.52.0 | `[]` | `["--model", "<model>"]` | **Verified** — bare invocation is interactive and help lists `-m, --model`. |
| Cursor CLI (`cursor-agent`) | 2025.09.18-7ae6800 | `[]` | `["--model", "<model>"]` | **Verified** — bare invocation starts the agent and help lists `--model <model>`. |

Probe commands:

```bash
claude --help
codex --help
opencode --help
cline --help
kimi --help
gemini --help
cursor-agent --help
```

The Kimi executable was absent from the adapter's launchd-safe search path as
well as the interactive shell path. Its row is intentionally not inferred from
another product, documentation snippet, or a similarly named binary.

## Identity and lifecycle

`TerminalProcessSpec.agentProvider` carries vendor identity into the existing
terminal controller. The editor tab shows the CLI name; the Terminals panel
and Control-Tab switcher add the provider mark beside that same text.
Resources registers the child as `.agentTerminal`, displayed as **Agent
Terminal**, while Ensemble `.agent` children remain **Ensemble Agent** and
login shells remain **Terminal**.

Agent Terminals use the normal terminal exit, attention, parking, and close
pipeline. Like all terminal editor resources under ADR 0014, they are
ephemeral and never restored after relaunch. No output capture is added:
capturing an interactive conversation would turn user terminal activity into
silent durable evidence and would falsely imply Ensemble run semantics.

## Vendor marks cannot render inside a SwiftUI `Menu` (UX-03)

**Rule: never put a vendored-asset icon in SwiftUI menu content on macOS. Use
`Label(_:systemImage:)` there, and put vendor identity in a normal view.**

SwiftUI bridges `Menu` content to AppKit's `NSMenu`/`NSMenuItem`. An
`NSMenuItem` draws `item.image` at the **image's own size** and honors no
SwiftUI layout modifiers, so `FileIconView`'s `.resizable().frame(width:height:)`
— the thing that makes the mark correct everywhere else — has no effect. Every
vendored `Resources/FileIcons/agent-*.svg` is authored `width="1em"
height="1em"`, which `NSImage` resolves to a **1×1 pt** intrinsic size. The
result was that all seven agent rows in the Terminals panel `+` menu drew as
tiny dots, while the same `FileIconView(icon:size: 18)` in the New Agent
Terminal sheet drew correctly.

This is **not** a catalog or asset defect. The assets are correct per the
normalization rule in [agent icon assets](agent-icon-assets.md) (upstream
`width`/`height` are preserved deliberately), and the catalog resolves the right
file for every `ConductorCLIID`. The container was the defect.

Measured evidence (macOS 26.5.2, Apple Swift 6.3.3, 2026-07-26):

```swift
// Every vendored agent mark:
NSImage(contentsOf: .../agent-codex.svg)!.size        // (1.0, 1.0)

// NSMenuItem does not correct it:
let item = NSMenuItem(title: "Codex", action: nil, keyEquivalent: "")
item.image = NSImage(contentsOf: .../agent-codex.svg)!
item.image!.size                                     // (1.0, 1.0)

// Which is why an SF Symbol survives in the same menu:
item.image = NSImage(systemSymbolName: "terminal", accessibilityDescription: nil)!
item.image!.size                                     // (18.0, 14.0)
```

`FileIconAssetsTests.vendoredAgentMarksHaveOnePointIntrinsicSizeInMenus` pins
all three measurements, so the next attempt to put a mark in a menu fails a test
instead of shipping dots.

A workaround exists — stamping `image.size = NSSize(width: 16, height: 16)`
before handing the `NSImage` to AppKit — and is deliberately **not** used: UX-03
moved agent identity out of the menu entirely, which is also the product
direction (no popups for a primary action).

**macOS redesign update (macOS build verification pending):** the Terminals
panel now offers "Start Agent ⌄", which opens a **popover**, not a `Menu`. This
1×1 pt `NSMenu` behaviour is the reason a popover is used: its rows are normal
SwiftUI views and render the vendor mark through `FileIconView` at 16 pt. The
nuance above still applies to any other `Menu` that would carry a vendor mark.

## Inline agent launcher contract (UX-03)

The Terminals panel's `+` menu now carries shell choices only. Agents launch
from an inline **Agents** section between the panel header and the session list:

- One card per provider from `AgentTerminalLaunchService.options()`, in
  `ConductorAdapterRegistry.all` order. No second discovery authority.
- `AgentLauncherModel.launchableOption(for:in:)` is the only path to a spawn. It
  re-checks the option's availability, so neither a pending card nor a stale
  ready card can reach the launch service.
- Cards are plain buttons, so Full Keyboard Access reaches them by Tab and
  activates by Return/Space. UX-03 mints **no** per-agent global chord: ⌘⇧ is
  already taken by n/f/g/l/k/p/e/a, and ⌘⇧A opens the Agent Terminal sheet.

### The launcher was an icon-only grid (UX2-03; superseded)

> **Superseded by the macOS redesign (macOS build verification pending).** The
> icon grid below is no longer the launcher. "Start Agent ⌄" opens a popover
> list that shows each agent's full name and its state. While the probe runs, the
> popover reads "Checking N agents…" instead of the `Agents (checking…)` header
> described below. The grid text is kept as history for the rules that still
> hold: unavailable providers stay visible with a reason, the name is never
> carried by an icon alone, and `nil` (probing) must never look like `[]`
> (resolved and empty).

The original anatomy — full-width rows with mark, name, and a status line, in a
240 pt scroller — read as heavy for what is a seven-item launcher. It is now a
`LazyVGrid` of icon-only cards directly under the panel header:

- `GridItem(.adaptive(minimum: 40, maximum: 60))`, 6 pt gutters, 40 pt-tall
  cards with the vendor mark at 20 pt. The grid reflows with the panel: four
  columns at ~250 pt, all seven on one line at ~400 pt. No `ScrollView` — seven
  cards are at most three short rows, and a scroller would greedily claim
  vertical space the session list needs.
- **No visible name.** That is only legitimate because every card carries the
  name in *both* `.help()` (`AgentLauncherRow.tooltip`) and
  `.accessibilityLabel` (`AgentLauncherRow.accessibilityLabel`). Both strings
  contain the display name in **every** state, and
  `TerminalsPanelTests.agentLauncherTooltipsAlwaysNameTheProvider` asserts it —
  an icon must never be the only carrier of meaning (AGENTS).
- Unavailable providers stay visible and disabled. Their treatment is dimming
  **plus a dashed border** — a shape difference, so it survives grayscale,
  Increase Contrast, and colour-blind vision — and the
  `AgentTerminalAvailability.reason` rides in the tooltip and the accessibility
  label. Dimming is never the sole signal, and nothing is silently hidden: the
  header still reads "*n* of 7 ready".
- Hover raises the card to `palette.hover` over 120 ms. Theme tokens only; no
  system accent.

### The probe needs a visible pending state, not an empty list

`options()` spawns one real CLI per provider to resolve installation and auth,
which is visibly slow on a cold run. Rendering an empty list during that window
reads as "no agents installed" — a lie while the answer is unknown. So:

- The panel holds `[AgentTerminalOption]?`; `nil` means *probing*, `[]` means
  *resolved and empty*. These must never look the same.
- While probing, `AgentLauncherModel.probingRows()` renders every known provider
  as a disabled, dashed card whose tooltip reads
  "*Name* — checking whether it is installed…", and the header reads
  `Agents (checking…)` with a spinner — the ready count is withheld until it is
  true. The grid is never empty and never fills in silently.
- The probe runs once per `.task(id:)` identity (workspace root + an explicit
  refresh token), never per render. The section's refresh control bumps that
  token; it is the only way to re-probe.

## The file-tree and agent icon catalogs stay separate (decision)

The Codex mark differs between the file tree and agent surfaces. That is
**intended**, and UX-03 keeps it:

- `Resources/FileIcons/codex.svg`, `claude.svg`, `gemini.svg` decorate
  **directories and files** (`.codex/`, `CLAUDE.md`, …) via
  `FileIconProvider`'s tables. They predate AT-01, come from a different source,
  and are byte-pinned by `FileIconAssetsTests`.
- `Resources/FileIcons/agent-*.svg` identify **providers** via
  `ConductorCLIIcons`, and come as a uniform seven-mark set from the pinned
  lobe catalog.

Pointing agent surfaces at the file-tree asset would couple provider identity to
file-name decoration and break the uniformity of the seven-mark set; pointing the
file tree at the agent assets would rewrite byte-pinned decoration for no
product gain.

One asset did need correcting: dogfooding showed the lobe `codex` mark was not
recognisable as Codex, which mattered more while the launcher was icon-only.
UX2-03 refreshed `agent-codex.svg` from the same pinned 1.94.0 catalog using the
`openai` slug — the fix went through the documented refresh path, *not* by
pointing the agent catalog at the file tree's `codex.svg`. Do the same for any
future mark; see [agent icon assets](agent-icon-assets.md).

## Why it matters

The one-action launch is useful only if it does not quietly become an
authorization boundary. Exact environment and verified-argv rules keep the
session equivalent to the vendor CLI the user chose to run, while distinct
identity prevents Resources and navigation surfaces from claiming it is an
Ensemble agent.

## Starting a profile in an Agent Terminal (2026-11-30)

Last verified: macOS 26 / Swift 6.2, source read on `main`; the handoff gives no test counts. Decision: the decision that agents live in the Agents pane ([`0054`](../decisions/0054-agents-and-their-setup-live-in-the-agents-pane.md)), which amends decision 22 of the decision about agent profiles ([`0053`](../decisions/0053-agent-profiles.md)).

- The Agents pane profile rows and the command palette ("Agent Terminal: Claude Code · Personal") start an Agent Terminal with a Claude Code or Codex profile (`WorkspaceSession.startAgentTerminal(_:profile:)`).
- `AgentTerminalLaunchService.specification(option:model:startingDirectory:profile:)` adds **only** the folder variable (`CLAUDE_CONFIG_DIR` or `CODEX_HOME`) and the remove list, through `AgentProfileEnvironment.apply`. The environment is otherwise still the curated `PATH` (plus `AGY_CLI_OSC7501` for Antigravity only).
- A profile for another agent throws `profileForOtherAgent`. A **missing folder throws `profileFolderMissing`**: no terminal starts and the user sees "The folder of the profile <name> is missing. Rafu did not start <agent>. Select Check on the profile in the Agents pane, or remove the profile." It never falls back to the default account.
- The tab and role badge read "Claude Code · Personal" (`title(displayName:profileName:)`). `TerminalProcessSpec.agentProfileName` holds the **name only** (no id, no path).
- The running row in the pane says "Activity and Up next use your default account." (`AgentsPanelModel.profileActivityLimit`): hooks are read from the default account's folder only.
- **The Agent Terminal sheet still starts the Default account.**
- No profile for Antigravity (it has no configuration-folder variable).

## Starting Rafu from a Rafu terminal leaks the other app's board environment (2026-11-29)

Last verified: macOS 26 / Swift 6.2; the incident is from the user's own use of Rafu Lightning started from a Rafu terminal. Source read on `main`; the handoff gives no test counts.

- **Symptom.** `claude` in an Agent Terminal or a sign-in sheet printed "Rafu did not answer" and exited 127, and the agent check resolved a wrapper script instead of the real CLI.
- **Cause.** `open -n` passes the caller's environment to the app. When a build script or a person starts Rafu from a Rafu Ensemble terminal, the app inherited that terminal's `RAFU_CANVAS_*` keys and the `rafu-canvas-shell-<id>` launcher folder first on `PATH`. The `claude` and `codex` scripts in that folder run `$RAFU_CANVAS_BRIDGE_CLI`, which a curated child environment does not have, so a discovered wrapper exits at once with status 127. Before the fix a wrapper left in `PATH` also made the launcher start the other terminal's wrapper in a loop.
- **Fixes (four places).**
  1. `TerminalChildEnvironment.sanitizeOwnEnvironment()` runs first thing at app start (`RafuApp.swift`): it unsets every inherited `RAFU_CANVAS_*` key and removes `rafu-canvas-shell-*` entries from `PATH`. `ownEnvironmentChanges(_:)` is the pure part that a test can check without touching `environ`.
  2. `RafuConductorEnvironment.withoutLauncherFolders(_:)` drops launcher folders from the path the adapters discover with (`discoverySearchPath`).
  3. The agent probes skip a Rafu wrapper file wherever it sits (`ClaudeCodeAdapter.isRafuLauncher(atPath:)` through `CanvasBridgeLaunch.isRafuWrapper`), so a wrapper is never taken for the real CLI.
  4. `script/build_and_run.sh` `open_app` launches with `env -u` for the five `RAFU_CANVAS_*` keys it names and a `PATH` without `rafu-canvas-shell-*` entries. See [`build-and-run.md`](build-and-run.md).
- **Sign-in sheet.** `TerminalHostView(keepsExitedContent: true)` keeps the last text on screen after the process ends, and the sheet shows an exit line. **SwiftTerm reports the raw `waitpid` status, not the exit code:** a process that runs `exit 3` arrives as 768 (verified 2026-11-29 with a pty child). `AgentProfileSignInExit.line(for:)` takes the low seven bits as a signal number and the next byte as the exit code ("The process ended with status 3."); a stop by the user has no code ("The process was stopped."). Any new code that reads `TerminalSessionStatus.exited` must do the same.

## Reproduction and verification

```bash
swift test --filter AgentTerminal
swift test --filter AgentTerminalProfile
swift test --filter TerminalChildEnvironment
swift test --filter AgentProfileSignInExit
swift test --filter ExecutableDiscoveryPath
swift test --filter 'TerminalsPanel|EditorTabSwitcher|ProcessAttribution'
swift test --filter FileIconAssets
swift test --no-parallel
```

`TerminalsPanelTests`' UX-03 group proves the pending-state roster, the reason
text on unavailable rows, the accessibility labels, the launch gate, and that a
ready row opens exactly one provider-carrying session.
`FileIconAssetsTests` pins the NSMenu measurements above.

The focused tests prove the gating matrix, PATH-only environment, absence of
Ensemble keys and output capture, adapter-directory prepend rule, verified-only
model flags, workspace containment, session reveal, provider identity, and
resource labels.

## Related

- [ADR 0004](../decisions/0004-embedded-terminal.md)
- [ADR 0014](../decisions/0014-terminal-as-editor-tab.md)
- [ADR 0018](../decisions/0018-conductor-external-agent-orchestration.md)
- [ADR 0021](../decisions/0021-agent-terminals.md)
- [AT-01 phase](../plans/phases/conductor/AT-01-agent-terminal-sessions.md)
- [UX-03 phase](../plans/phases/ux/UX-03-agent-identity-and-terminals.md)
- [PTY spawn and child environment](conductor-pty-spawn-and-child-environment.md)
- [Agent icon assets](agent-icon-assets.md)
