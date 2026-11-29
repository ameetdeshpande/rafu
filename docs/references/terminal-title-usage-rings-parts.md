# Terminal title bar usage rings: the parts (not wired)

- Applies to: `Sources/RafuApp/Views/TerminalTitleUsageRings.swift` (value, drop-order layout, accessibility text, leaf view), `Sources/RafuApp/Usage/TerminalTitleRingsPreference.swift`, `Sources/RafuCore/Usage/SessionTokenShare.swift`.
- Last verified: 2026-11-29, macOS 27.2. Both test modes passed on `main`. Nothing calls these types: no header, Settings control or palette command uses them. The app looks the same.

## Rule or observed behavior

- Marks: one ring for "this terminal" (14 pt) and two concentric rings for the account (16 pt; 5-hour window outside, weekly window inside). `RafuProgressRing.diameters(count: 2, size: 16, lineWidth: 2, gap: 1)` is `[16, 10]`, so no change to `RafuProgressRing` was needed. A window with no percent draws its track only, never a made-up zero arc. A percent that is `nil` or not finite counts as absent.
- Drop order (`TerminalTitleRingsLayout.resolve`, widths are on screen = board width times zoom): switch off gives hidden; account mark under 12 pt on screen (scale under 0.75) gives hidden; width under 380 gives hidden (500 while "Return to Board" shows); 440 and above adds the percent text. A warning mark (symbol plus text, never colour alone) shows only with the text, from `UsageLevelThresholds.high` (80).
- `SessionTokenShare` is an ESTIMATE: it counts only transcripts and rollouts on this Mac, and a provider can weigh cached tokens in another way. Callers must say "about" and "estimate". A known session with no tokens in the window gives 0; an unknown session or no account tokens gives `nil` (no mark). Sums saturate at `Int.max`.
- Token keys (key names only): Claude Code answer line has top-level `timestamp` and `message.usage` with `input_tokens`, `output_tokens`, `cache_creation_input_tokens`, `cache_read_input_tokens` (all four are added). Codex line: `type == "event_msg"`, `payload.type == "token_count"`, `payload.info.last_token_usage.total_tokens` (this turn).
- Preference key `usage.terminalTitleRings`, default on, with a task-local test override.

## Why it matters

- UNVERIFIED: Claude Code may write more than one line for one answer. The share is a ratio of two sums made the same way, so a repeat moves it little. No de-duplication rule exists until a real file shows one.
- UNVERIFIED: two rings at 16 pt may be hard to tell apart on screen. The sizes are named constants, so a hand test of the wiring package can change them in one place.
- The pure types are declared `nonisolated` in their primary declaration (see [`nonisolated-extension-isolation-trap.md`](nonisolated-extension-isolation-trap.md)).
- The rule that a visible board with rings keeps the 300-second usage refresh running would amend the decision record about connected usage refresh (ADR 0027). Not done; it belongs to the wiring package.

## Reproduction or evidence

- `Tests/RafuCoreTests/SessionTokenShareTests.swift`, `Tests/RafuAppTests/TerminalTitleUsageRingsTests.swift` (width table at 320, 379, 380, 439, 440, 499, 500 with and without "Return to Board").

## Verification

```bash
swift test --filter SessionTokenShareTests
swift test --filter TerminalTitleUsageRingsTests
```

## Related code, ADRs, and phases

- [`usage-rings-and-pace.md`](usage-rings-and-pace.md). Open user decisions (from the brief): what the terminal ring means; if an account with no percent shows an empty ring.
