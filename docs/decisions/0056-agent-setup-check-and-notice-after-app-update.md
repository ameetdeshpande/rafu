# ADR 0056: Check agent connections once after an app update and show one reviewed notice

- **Status:** Accepted (2026-12-05) on the user's direction ("recommendations for all 14"). **Built on `main`**
  (merge commits `9bb3127c` and `e1b0008e`).
- **Date:** 2026-12-05
- **Amends in words:** the decision record about the Agents pane and combined Connect
  ([`0054-agents-and-their-setup-live-in-the-agents-pane.md`](0054-agents-and-their-setup-live-in-the-agents-pane.md)):
  decision 8 and Consequences add a fourth read case (one launch read per agent after an app version change), and
  partial hook entries now read `.outdated` for every agent.
- **Related:** [`agents-pane-and-connect.md`](../references/agents-pane-and-connect.md),
  [`agent-hooks-and-now-playing.md`](../references/agent-hooks-and-now-playing.md),
  the decision record about Rafu popups ([`0033-rafu-popup-language.md`](0033-rafu-popup-language.md)),
  and the decision record about app updates with Sparkle ([`0058-app-updates-with-sparkle-and-signed-releases.md`](0058-app-updates-with-sparkle-and-signed-releases.md)).

## Context

After a Rafu update, agent hook entries, tool entries, or skill files can become outdated or missing for the new app
copy. Before this change, Rafu did not read agent files at launch (except to refresh an already-installed hook helper),
so an outdated or lost connection stayed silent until the user opened the Agents pane. In addition:

- Only Antigravity could report `.outdated` for activity hooks. For Claude Code, Codex, and Cursor, missing events read
  as `.notConnected`, which erased the stored record that the agent had been connected.
- Hook entries are separate for Rafu and Rafu Lightning. Connecting an agent in Rafu Lightning did not connect it in
  Rafu, and the user received no notice when opening the release app.
- The terminal first-run strip stopped showing after "Not Now" across all later versions.

## Decision

1. **Detect version changes per app copy.** `AppVersionChange.thisLaunch` (`Sources/RafuCore/AppVersionChange.swift`)
   compares `RafuBuildInformation.version` against `app.lastLaunchedVersion` in `UserDefaults.standard` once per
   process launch and writes the current version. Because Rafu and Rafu Lightning have separate defaults domains, each
   copy tracks its own launches. A downgrade is also a change.
2. **Run one bounded read per agent after a version change, with no writes.** `AgentSetupUpdateCheck.shared.start()`
   runs at launch after `AgentConnectNoticeStore.shared.activate()`. It runs only when `AppVersionChange.thisLaunch` is
   `.changed`, or on `.firstLaunch` of a build with this check when at least one hook provider was already connected
   (`AgentSetupUpdatePolicy.shouldCheck`). On an unchanged version, it reads nothing. When it runs, it reads each
   configurable agent's files once, off the main actor, through `AgentIntegrationStatusStore.refresh(_:includeTools:)`,
   checks executable files on `PATH` without starting a process, and checks whether the other app copy has hook entries.
   It writes no agent file.
3. **Partial hook entries read `.outdated` for every agent.** `AgentHookConfiguration.activityState` now returns
   `.outdated` when a provider file has at least one Rafu activity entry but not every required event entry. Activity
   tracking keeps working and the row shows "Needs update" instead of losing the connection state.
4. **Track prior connections, used agents, and intentional disconnects in `UserDefaults`.** `AgentSetupMemory` stores
   three per-copy lists (names only, no paths or file contents):
   - `agentSetup.wasInPlace`: `<agent>.<piece>` keys (such as `antigravity.activity`) added whenever a piece reads
     `.inPlace`, and seeded once from `agentTrackingConnectedProviders` before the first read. A reviewed Disconnect
     removes the agent's keys.
   - `agentSetup.usedAgents`: agents that Rafu saw start in a terminal. The check unions this set with agents that have
     entries in the other app copy and agents in `wasInPlace`.
   - `agentSetup.disconnectedAgents`: agents that the user disconnected through a reviewed Disconnect. A reviewed
     Connect removes the agent. Clicking "Later" on the alert never adds to this list.
5. **Compute the open set and filter the alert.** `AgentSetupUpdatePolicy.needs` includes an agent when:
   - any piece is `.outdated` (reason: `.olderRafu`), or
   - a piece is `.missing` and is in `wasInPlace` (reason: `.removed`), or
   - a piece is `.missing` and the agent is both installed and used on this Mac (reason: `.notConnectedHere`, with an
     optional note when only the other app copy is connected).
   Unreadable files are omitted so they never cause a false alarm. For the alert sheet, `alertNeeds` excludes agents in
   `disconnectedAgents`, except when a piece has reason `.olderRafu`. The Agents-pane card keeps the full list.
6. **Show one Rafu popup sheet per version and open set, plus an Agents-pane card.**
   - The alert uses `RafuPopupPresenter.presentSheet` (`AgentSetupUpdatePopup`), never `NSAlert` and never `runModal`.
     It waits for the first key workspace window (`NSWindow.didBecomeKeyNotification`) with no attached sheet.
   - `agentSetup.updateNotice.told` stores `"<version>|<sorted open keys>"`. The alert shows at most once for each
     value.
   - The Agents pane shows `AgentSetupUpdateCard` (backed by `agentSetup.updateNotice.card` and
     `agentSetup.updateNotice.otherCopy`) until the user clicks "Later" or connects every listed agent.
   - No macOS notification is used: Rafu is already in front at launch and the user can deny system notifications.
7. **"Review All…" reviews one agent at a time.** Clicking "Review…" in the alert or "Review All…" on the card opens
   the Agents pane and runs the existing combined review sheet for each agent in sequence. Cancel stops the sequence.
   Nothing writes without its review sheet.
8. **Reset the terminal strip for open agents.** When the check finds open agents, it calls
   `AgentConnectNoticeStore.forgetShown(for:)` for those agents so the terminal strip can appear one more time in the
   new version.

## Alternatives considered

- **Show only the Agents-pane card with no launch alert.** Rejected: users who do not open the Agents pane after an
  update would not learn that hooks or tools are outdated.
- **Auto-update agent files at launch without a review sheet.** Rejected: breaks Rafu's standing rule that user agent
  configuration files change only after explicit review.
- **List only previously connected agents.** Rejected on user direction: an agent that is installed and used on the Mac
  (for example, connected in Rafu Lightning only) should also be listed after an update.
- **Use `NSAlert`.** Rejected: violates the decision record about Rafu popups (ADR 0033) and fails `RafuDialogPolicyTests`.

## Consequences

- Launch reads agent setup files once after an update (and once on the first launch of this build if an agent was
  previously connected). Unchanged launches still read nothing.
- Skills live in shared user folders across Rafu and Rafu Lightning; the once-per-version-and-open-set `told` key
  prevents repeated alerts if the two copies disagree on skill versions.
- An agent that the user disconnected on purpose does not trigger the alert after later updates unless an older Rafu
  piece remains.

## Revisit trigger

A change to per-profile hook files, a new setup piece beyond hooks/tools/skills, or a combined post-update sheet that
also covers permissions.

## Related paths

`Sources/RafuCore/AppVersionChange.swift`, `Sources/RafuCore/AgentTracking/AgentHookConfiguration.swift`,
`Sources/RafuCore/AgentTracking/AgentHookAntigravityConfiguration.swift`,
`Sources/RafuCore/AgentTracking/AgentHookInstaller.swift`,
`Sources/RafuApp/Agents/AgentSetupUpdatePolicy.swift`, `Sources/RafuApp/Agents/AgentSetupUpdateCheck.swift`,
`Sources/RafuApp/Agents/AgentSetupUpdateCard.swift`, `Sources/RafuApp/Agents/AgentIntegrationStatusStore.swift`,
`Sources/RafuApp/Agents/AgentConnectNoticeStore.swift`, `Sources/RafuApp/Agents/AgentsPanelView.swift`,
`Sources/RafuApp/App/ExternalOpenRequests.swift`.
