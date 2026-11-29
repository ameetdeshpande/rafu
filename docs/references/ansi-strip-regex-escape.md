# ANSI-strip regular expression: `\u{001B}` removes nothing

- Applies to: the `stripANSI` helpers of the Conductor adapters: `CursorAdapter.swift` (line 393), `GeminiCLIAdapter.swift` (line 268), `OpenCodeAdapter.swift` (line 275, same escape, a different character class), and any new regular expression written in a Swift raw string.
- Last verified: 2026-11-29, found while writing `AntigravityAdapter`. Toolchain version not stated in the handoff. Status: existing bug, NOT fixed.

## Rule or observed behavior

- The three adapters above use `#"\u{001B}\[[0-?]*[ -/]*[@-~]"#` with `replacingOccurrences(..., options: .regularExpression)`. Swift reads `\u{001B}` as an escape only in a normal string literal. In a raw string (`#"..."#`) it stays as text, and ICU regular expressions do not read `\u{…}`. So the pattern matches no escape character, and the helper removes nothing.
- The ICU form is `\x1B` (or `\u001B`). `AntigravityAdapter` uses `#"\x1B\[[0-?]*[ -/]*[@-~]"#` and has a comment that says why.

## Why it matters

- Colour codes in a probe's output stay in the text that the adapters parse (version line, help text, model rows). Today the CLIs print none when output is not a terminal, so no failure was seen. A CLI that adds colour would break those parsers with no test failure, because the tests use clean fixtures.

## Reproduction or evidence

- Reading the three pattern strings against the Antigravity adapter's pattern. No run that shows the bug on real output was made.

## Verification

- A fix needs a test with a string that contains a real `ESC [ 3 1 m` sequence and expects it removed. Change the three patterns, then run `swift test --filter ConductorAdapter` family tests. Not done in this increment.

## Related code, ADRs, and phases

- [`antigravity-cli.md`](antigravity-cli.md); [`conductor-adapter-gemini-cursor.md`](conductor-adapter-gemini-cursor.md); [`conductor-adapter-opencode-cline-kimi.md`](conductor-adapter-opencode-cline-kimi.md).
