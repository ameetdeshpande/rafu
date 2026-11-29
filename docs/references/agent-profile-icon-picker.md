# Agent profile icon picker

- Applies to: `Sources/RafuApp/AgentProfiles/AgentProfileIconCatalogue.swift`, `AgentProfileIconPicker.swift`, `AgentProfileIconPickerModel.swift`, `AgentProfileIconView.swift`, `Sources/RafuCore/AgentProfiles/AgentProfileIcon.swift`, and the bundled files `Resources/ProfileIcons/symbols.json` and `emoji.json`.
- Last verified: 2026-11-29, macOS 27.2.

## Rule or observed behavior

- The catalogue holds 258 SF Symbols and 220 emoji. Each entry has an id, a name, a category, a value and keywords. The catalogue is the guard: a stored or typed value outside it is refused (`contains`, `validated`).
- Every symbol was checked against the macOS SF Symbols data file `CoreGlyphs.bundle/Contents/Resources/name_availability.plist`. Check again after each SF Symbols update.
- Bounds: file size 256 KiB, 1,000 entries, 240 search results.
- The picker uses `RafuSegmentedPicker` for the Symbols / Emoji switch. `.pickerStyle(.segmented)` is banned in `Sources/RafuApp` by a source-policy test, and so is `.alert(`. See [`repository-policy-tests.md`](repository-policy-tests.md). Search indexes are built once in the catalogue initializer, never in a view.

## Why it matters

- The availability file is the offline source for "does this symbol exist on macOS".
- The policy tests fail far from the cause; the right control is named above.

## Reproduction or evidence

- The counts (258 and 220) and the plist check are from the coordinator's handoff.

## Verification

```bash
swift test --filter "AgentProfileIcon|ThemedControlStyleScanTests|RafuDialogPolicyTests"
```

## Related code, ADRs, and phases

- [`agent-profiles.md`](agent-profiles.md), [`../decisions/0053-agent-profiles.md`](../decisions/0053-agent-profiles.md).
