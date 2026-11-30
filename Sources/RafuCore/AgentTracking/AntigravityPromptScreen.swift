import Foundation

/// Reads whether Antigravity's (`agy`) screen shows its idle prompt with an
/// empty input row and no picker, menu or dialog. Pure, so it is tested on
/// screen captures.
///
/// The rule (hand captures of `agy` 1.5.20 at 80 and 120 columns): the last
/// screen row that is not blank starts with `? for shortcuts`. That hint is
/// there only at the idle prompt with an empty input row, in each mode
/// (auto, plan, default, accept-edits). It is gone when the input row holds
/// text, while `agy` works (`esc to cancel`), with the `/` menu open
/// (`esc to cancel`), in the `/model` picker and the `/effort` slider (a
/// `Keyboard: …` row and the mode row), and after Escape from the `/` menu
/// (the input keeps `/`).
///
/// The input row is never read: an empty input row shows placeholder text in
/// some modes ("Auto mode: edits & safe commands auto-approved …").
public nonisolated enum AntigravityPromptScreen {
    /// The hint at the start of the bottom row of the idle prompt.
    public static let idleHint = "? for shortcuts"

    /// `true` only when the last non-blank row of `lines` starts with
    /// `idleHint` (leading spaces allowed). An empty screen is `false`.
    public static func showsIdlePrompt(_ lines: [String]) -> Bool {
        guard
            let last = lines.last(where: {
                !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            })
        else { return false }
        let row = last.drop(while: { $0 == " " })
        return row.hasPrefix(idleHint)
    }
}
