import Foundation

/// The Antigravity CLI (`agy` 1.5.20) folder-trust dialog, for terminals Rafu
/// starts.
///
/// Rows of the dialog, top to bottom (transcribed from two screenshots of
/// `agy` 1.5.20; exact column spacing is not known, so rows are compared
/// trimmed, with runs of spaces collapsed):
///
/// ```text
/// Accessing workspace:
///
/// /private/tmp/.../agy-kit/work
///
/// Do you trust the contents of this project?
///
/// Antigravity CLI requires permission to read, edit, and execute files here.
///
/// > Yes, I trust this folder
///   No, exit
///
///   ↑/↓ Navigate · enter Confirm
///                                                     auto · Gemini 4 Neon · high
/// ```
///
/// "Yes" is preselected and Return accepts it. This type holds the narrow rules
/// for answering that one dialog and no other. It is pure: it reads lines and
/// never touches a terminal.
public nonisolated enum AntigravityTrustPrompt {
    public static let confirmedNotice = "Rafu trusted this folder for Antigravity."
    public static let unconfirmedNotice =
        "Rafu could not answer Antigravity's folder question; answer it in the terminal."

    private static let header = "Accessing workspace:"
    private static let title = "Doyoutrustthecontentsofthisproject?"
    private static let acceptOption = "Yes, I trust this folder"
    private static let exitOption = "No, exit"
    /// Marks a terminal UI draws before the selected row. The screenshots
    /// show `>`; the others are the usual glyphs for the same mark.
    private static let selectionMarks: Set<String> = [">", "❯", "›", "▸", "▶"]
    /// Mode names `agy --help` lists for `--mode`, as the status line may show them.
    private static let modes: Set<String> = [
        "auto", "plan", "accept-edits", "accept edits", "accept_edits",
    ]
    private static let hintKeys: Set<String> = [
        "enter", "return", "esc", "escape", "tab", "↑/↓", "↑↓", "↑", "↓", "space",
    ]

    /// True only when `lines` show the complete trust dialog with "Yes, I trust
    /// this folder" selected. Every part must be present:
    ///
    /// - an "Accessing workspace:" row that starts its row;
    /// - the "Do you trust the contents of this project?" title after it
    ///   (wrapped rows are joined for this search);
    /// - exactly one row that is the selection mark and "Yes, I trust this
    ///   folder", after the title;
    /// - "No, exit" as the next row with content, with no selection mark.
    ///
    /// The dialog must also be the tail of the sample: after "No, exit" only
    /// blank rows, at most one key-hint row (`↑/↓ Navigate · enter Confirm`),
    /// and then at most one status row (`auto · Gemini 4 Neon · high`) may
    /// follow. Anything else below it (a tool-permission question, an agent's
    /// text) gives no match. Any code fence in view means the text is a
    /// quotation. NUL cells count as spaces.
    public static func matches(_ lines: [String]) -> Bool {
        let rows = lines.map(cleaned)
        guard !rows.contains(where: { $0.hasPrefix("```") || $0.hasPrefix("~~~") }) else {
            return false
        }
        let selected = rows.indices.filter { isSelectedAccept(rows[$0]) }
        guard selected.count == 1, let selectedRow = selected.first else { return false }
        let above = rows[..<selectedRow]
        guard let headerRow = above.lastIndex(where: { normalized($0) == header }) else {
            return false
        }
        let titleText = rows[(headerRow + 1)..<selectedRow].joined()
            .filter { !$0.isWhitespace }
        guard titleText.contains(title) else { return false }
        return isDialogTail(rows[(selectedRow + 1)...])
    }

    /// Everything that must hold before Rafu may answer the dialog.
    /// - `settingOn`: Settings ▸ Ensemble "Trust the folder automatically when
    ///   Rafu starts Antigravity".
    /// - `launchedByRafu`: Rafu's own code started this `agy` (a launch record,
    ///   never an inference from terminal output).
    /// - `boardMode`: the Agent control of the Ensemble that shows the terminal,
    ///   or `nil` when the terminal is not on a board (an Agent Terminal tab).
    ///   On a board only Allow answers.
    public static func mayConfirm(
        settingOn: Bool, launchedByRafu: Bool, boardMode: CanvasAgentControlMode?
    ) -> Bool {
        guard settingOn, launchedByRafu else { return false }
        guard let boardMode else { return true }
        return boardMode == .allow
    }

    private static func cleaned(_ line: String) -> String {
        String(line.map { $0 == "\u{0}" ? " " : $0 })
            .trimmingCharacters(in: .whitespaces)
    }

    private static func normalized(_ row: String) -> String {
        row.split(whereSeparator: { $0.isWhitespace }).joined(separator: " ")
    }

    /// `> Yes, I trust this folder`, with the mark and the text alone on the row.
    private static func isSelectedAccept(_ row: String) -> Bool {
        let text = normalized(row)
        guard let space = text.firstIndex(of: " ") else { return false }
        let mark = String(text[..<space])
        return selectionMarks.contains(mark) && text[text.index(after: space)...] == acceptOption
    }

    /// Rows after the selected option: "No, exit", then at most a key-hint row,
    /// then at most a status row.
    private static func isDialogTail(_ rest: ArraySlice<String>) -> Bool {
        var content = rest.filter { !$0.isEmpty }.map(normalized)[...]
        guard content.first == exitOption else { return false }
        content = content.dropFirst()
        if let next = content.first, isKeyHint(next) { content = content.dropFirst() }
        if let next = content.first, isStatusLine(next) { content = content.dropFirst() }
        return content.isEmpty
    }

    /// `↑/↓ Navigate · enter Confirm` and its relatives: short segments split on
    /// `·`, each starting with a key name; one of them is Enter or Return.
    private static func isKeyHint(_ text: String) -> Bool {
        guard text.count <= 120 else { return false }
        let segments = segments(of: text)
        guard !segments.isEmpty else { return false }
        for segment in segments {
            let words = segment.split(separator: " ")
            guard (2...4).contains(words.count), let key = words.first,
                hintKeys.contains(key.lowercased())
            else { return false }
        }
        return segments.contains {
            let key = $0.split(separator: " ").first?.lowercased()
            return key == "enter" || key == "return"
        }
    }

    /// `auto · Gemini 4 Neon · high`: mode · model · effort. The first segment
    /// must be a known mode name.
    private static func isStatusLine(_ text: String) -> Bool {
        guard text.count <= 120 else { return false }
        let segments = segments(of: text)
        guard (2...4).contains(segments.count), let mode = segments.first,
            modes.contains(mode.lowercased())
        else { return false }
        return segments.allSatisfy { !$0.isEmpty && $0.count <= 48 }
    }

    private static func segments(of text: String) -> [String] {
        text.split(omittingEmptySubsequences: false, whereSeparator: { $0 == "·" || $0 == "•" })
            .map { $0.trimmingCharacters(in: .whitespaces) }
    }
}
