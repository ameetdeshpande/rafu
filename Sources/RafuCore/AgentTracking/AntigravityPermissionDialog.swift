import Foundation

/// The Antigravity (`agy` 1.5.20) command permission dialog, read from the
/// visible rows of a terminal. Pure: it reads lines and never touches a
/// terminal.
///
/// Rows of the dialog, top to bottom (hand capture of `agy` 1.5.20 in a Rafu
/// Lightning terminal; the same dialog shows in `accept-edits` and `plan`;
/// `auto` asks nothing for a safe command):
///
/// ```text
/// Command
/// ────────────────────────────
/// Requesting permission for:
///   mkdir capture-dir
/// Run this command?
/// > 1. Yes, run command
///   2. Yes, and always allow in this conversation for commands that start with 'mkdir'
///   3. Yes, and always allow for commands that start with 'mkdir' (Persist to settings.json)
///   4. No, cancel
///
///   ↑/↓ Navigate · tab Amend · ctrl+g edit/expand command
///   esc to cancel
/// ```
///
/// A long command wraps, then is cut with `...` (about six rows). The
/// quoted prefix is the first word, or more (`'git status'`, or the whole
/// command for `rm`). One digit answers at once, with no Return: 1 = allow
/// once, 2 = allow in this conversation, 3 = allow always and write a rule
/// to `settings.json`, 4 = no. Exact column spacing is not known, so rows
/// are compared trimmed, with runs of spaces collapsed; a wrapped option
/// row is joined to its row with one space. NUL cells count as spaces.
///
/// Only this dialog is known. A file-edit or tool-server dialog was not
/// captured, so `read` returns `nil` for it, and Up next shows "Open
/// terminal".
public nonisolated struct AntigravityPermissionDialog: Equatable, Sendable {
    /// What an option does.
    public enum OptionClass: String, Equatable, Sendable {
        /// "Yes, run command": allows this one call.
        case allowOnce
        /// "No, cancel": denies this one call.
        case denyOnce
        /// "… always allow in this conversation …": a grant for the session.
        case conversation
        /// "… (Persist to settings.json)": a lasting rule in the person's
        /// settings. Never offered from Up next.
        case persist
    }

    /// One option row: its number (the key that chooses it), its whole
    /// text and its class.
    public struct Row: Equatable, Sendable {
        public let number: Int
        public let text: String
        public let optionClass: OptionClass
    }

    public static let title = "Command"
    static let requestLine = "Requesting permission for:"
    static let questionLine = "Run this command?"
    static let allowOnceText = "Yes, run command"
    static let denyOnceText = "No, cancel"
    static let conversationHead =
        "Yes, and always allow in this conversation for commands that start with '"
    static let conversationTail = "'"
    static let persistHead = "Yes, and always allow for commands that start with '"
    static let persistTail = "' (Persist to settings.json)"
    static let navigationFooter = "↑/↓ Navigate · tab Amend · ctrl+g edit/expand command"
    static let cancelFooter = "esc to cancel"
    /// The most rows the command may take between the two fixed lines.
    static let maximumCommandRows = 16
    /// Marks a terminal UI draws before the selected row. The capture shows
    /// `>`; the others are the usual glyphs for the same mark.
    static let selectionMarks: Set<Character> = [">", "❯", "›", "▸", "▶"]
    static let modes: Set<String> = [
        "auto", "plan", "accept-edits", "accept edits", "accept_edits",
    ]

    /// The options, in screen order: 1 allow once, 2 conversation, 3
    /// persist, 4 deny once.
    public let rows: [Row]
    /// The number of the row with the selection mark.
    public let selectedNumber: Int
    /// The quoted command prefix of rows 2 and 3.
    public let commandPrefix: String
    /// The command rows as shown: the indent and trailing spaces trimmed,
    /// inner spaces kept exactly.
    public let shownCommandRows: [String]

    public func row(number: Int) -> Row? { rows.first { $0.number == number } }

    public func row(_ optionClass: OptionClass) -> Row? {
        rows.first { $0.optionClass == optionClass }
    }

    /// Whether the dialog shows exactly `command`, and the quoted prefix
    /// starts it. Each command row (its indent trimmed) must appear in the
    /// command exactly, spaces included, in order; only at a row join may
    /// the command hold a run of white space (the wrap point or a line
    /// break) that the screen does not show. Nothing may be left over. A
    /// command that `agy` cut with `...` therefore never matches: the row
    /// is then "Open terminal" only.
    public func shows(command: String) -> Bool {
        guard command.hasPrefix(commandPrefix), !shownCommandRows.isEmpty else { return false }
        var rest = Substring(command).drop(while: \.isWhitespace)
        for (index, row) in shownCommandRows.enumerated() {
            if index > 0 { rest = rest.drop(while: \.isWhitespace) }
            guard !row.isEmpty, rest.hasPrefix(row) else { return false }
            rest = rest.dropFirst(row.count)
        }
        return rest.allSatisfy(\.isWhitespace)
    }

    /// The dialog in `lines` (the full viewport), or `nil` unless every part
    /// is there exactly:
    ///
    /// - no code fence in view (text in a fence is a quotation);
    /// - "Command", an optional rule row, "Requesting permission for:", one
    ///   to `maximumCommandRows` command rows, "Run this command?";
    /// - then exactly the four option rows of the table, numbered 1 to 4, of
    ///   which exactly one carries the selection mark, and rows 2 and 3 name
    ///   the same prefix;
    /// - then only the footer rows, at most one status row (`auto · Gemini
    ///   … · high`) and blank rows: the dialog is the tail of the screen.
    ///
    /// The dialog block must be unique: between the title and "Run this
    /// command?" there is exactly one "Requesting permission for:" row, no
    /// second "Command" row and no rule row other than the one under the
    /// title, and the rows just above the title hold no second request row.
    /// So a command whose text imitates those rows (`Command`, a rule,
    /// `Requesting permission for:`, `echo safe`) gives no dialog.
    public static func read(_ lines: [String]) -> AntigravityPermissionDialog? {
        let exact = lines.map(cleaned)
        let rows = exact.map(normalized)
        guard !rows.contains(where: { $0.hasPrefix("```") || $0.hasPrefix("~~~") }) else {
            return nil
        }
        guard let question = rows.lastIndex(of: questionLine) else { return nil }
        // The highest request row close enough to the question.
        let window = max(0, question - maximumCommandRows - 1)..<question
        guard let request = rows[window].firstIndex(of: requestLine) else { return nil }
        let commandRows = (request + 1..<question).map { exact[$0] }.filter { !$0.isEmpty }
        guard !commandRows.isEmpty else { return nil }
        // Above the request row: an optional rule, then the title.
        let above = (0..<request).reversed().filter { !rows[$0].isEmpty }
        guard var titleIndex = above.first else { return nil }
        if isRule(rows[titleIndex]) {
            guard above.count > 1 else { return nil }
            titleIndex = above[1]
        }
        guard rows[titleIndex] == title else { return nil }
        // One dialog only: no imitated rows inside the block or just above it.
        let inside = rows[(request + 1)..<question]
        guard
            !inside.contains(where: {
                $0 == requestLine || $0 == title || $0 == questionLine || isRule($0)
            }),
            !rows[max(0, titleIndex - maximumCommandRows - 2)..<titleIndex].contains(requestLine)
        else { return nil }
        return options(after: rows[(question + 1)...], commandRows: commandRows)
    }

    // MARK: Private

    private struct RawOption {
        let marked: Bool
        let number: Int
        var text: String
        /// A blank row came after this option row.
        var closed = false
    }

    /// The four options and the tail after them.
    private static func options(after rest: ArraySlice<String>, commandRows: [String])
        -> AntigravityPermissionDialog?
    {
        var raw: [RawOption] = []
        var index = rest.startIndex
        while index < rest.endIndex {
            let row = rest[index]
            if row.isEmpty {
                if !raw.isEmpty { raw[raw.count - 1].closed = true }
                index += 1
                continue
            }
            if let option = option(row) {
                guard raw.count < 4 else { return nil }
                raw.append(option)
            } else if raw.count == 4, isFooter(row) {
                break
            } else if let last = raw.last, !last.closed {
                // A wrapped option row.
                raw[raw.count - 1].text += " " + row
            } else {
                return nil
            }
            index += 1
        }
        guard raw.count == 4, isTail(rest[index...]) else { return nil }
        let marked = raw.filter(\.marked)
        guard marked.count == 1, let selected = marked.first?.number else { return nil }
        guard raw.map(\.number) == [1, 2, 3, 4] else { return nil }
        let texts = raw.map { normalized($0.text) }
        guard texts[0] == allowOnceText, texts[3] == denyOnceText,
            let conversation = quoted(texts[1], head: conversationHead, tail: conversationTail),
            let persist = quoted(texts[2], head: persistHead, tail: persistTail),
            conversation == persist
        else { return nil }
        let classes: [OptionClass] = [.allowOnce, .conversation, .persist, .denyOnce]
        return AntigravityPermissionDialog(
            rows: zip(raw, zip(texts, classes)).map {
                Row(number: $0.number, text: $1.0, optionClass: $1.1)
            },
            selectedNumber: selected, commandPrefix: conversation, shownCommandRows: commandRows)
    }

    /// `> 1. Yes, run command` or `2. …`: an optional mark, a number, a dot,
    /// a space, then the text.
    private static func option(_ row: String) -> RawOption? {
        var text = Substring(row)
        var marked = false
        if let first = text.first, selectionMarks.contains(first) {
            marked = true
            text = text.dropFirst().drop(while: { $0 == " " })
        }
        let digits = text.prefix(while: \.isASCII).prefix(while: \.isNumber)
        guard digits.count == 1, let number = Int(digits) else { return nil }
        text = text.dropFirst(digits.count)
        guard text.hasPrefix(". ") else { return nil }
        let body = text.dropFirst(2).trimmingCharacters(in: .whitespaces)
        guard !body.isEmpty else { return nil }
        return RawOption(marked: marked, number: number, text: body)
    }

    /// The text between `head` and `tail`, when `text` is exactly that.
    private static func quoted(_ text: String, head: String, tail: String) -> String? {
        guard text.hasPrefix(head), text.hasSuffix(tail),
            text.count > head.count + tail.count
        else { return nil }
        let inner = text.dropFirst(head.count).dropLast(tail.count)
        guard !inner.contains("'") else { return nil }
        return String(inner)
    }

    private static func isFooter(_ row: String) -> Bool {
        let text = normalized(row)
        return text == navigationFooter || text == cancelFooter
            || text == navigationFooter + " · " + cancelFooter
    }

    /// After the options: the footer rows in order, then at most one status
    /// row, with blank rows anywhere.
    private static func isTail(_ rest: ArraySlice<String>) -> Bool {
        var content = rest.filter { !$0.isEmpty }.map(normalized)[...]
        if content.first == navigationFooter + " · " + cancelFooter {
            content = content.dropFirst()
        } else {
            if content.first == navigationFooter { content = content.dropFirst() }
            if content.first == cancelFooter { content = content.dropFirst() }
        }
        if let next = content.first, isStatusLine(next) { content = content.dropFirst() }
        return content.isEmpty
    }

    /// `auto · Gemini 4 Neon · high`: mode · model · effort.
    private static func isStatusLine(_ text: String) -> Bool {
        guard text.count <= 120 else { return false }
        let segments = text.split(
            omittingEmptySubsequences: false, whereSeparator: { $0 == "·" || $0 == "•" }
        ).map { $0.trimmingCharacters(in: .whitespaces) }
        guard (2...4).contains(segments.count), let mode = segments.first,
            modes.contains(mode.lowercased())
        else { return false }
        return segments.allSatisfy { !$0.isEmpty && $0.count <= 48 }
    }

    /// A row of only rule characters.
    private static func isRule(_ row: String) -> Bool {
        let rules: Set<Character> = ["─", "━", "═", "-", "—", "▔", "▁"]
        return row.count >= 3 && row.allSatisfy { rules.contains($0) }
    }

    private static func cleaned(_ line: String) -> String {
        String(line.map { $0 == "\u{0}" ? " " : $0 }).trimmingCharacters(in: .whitespaces)
    }

    private static func normalized(_ row: String) -> String {
        row.split(whereSeparator: { $0 == " " || $0 == "\t" }).joined(separator: " ")
    }
}

/// One Antigravity permission question that Up next may answer: the terminal
/// status, the hook event and the screen agree. Pure.
public nonisolated struct AntigravityPermissionMatch: Equatable, Sendable {
    /// The label `agy` puts in the status message for a tool (`Approve
    /// <label>: <detail>`), by `toolCall.name`. Only the checked pair: the
    /// hand capture showed "Approve Bash" for `run_command`.
    public static let toolLabels: [String: String] = [
        AgentPermissionRequestSummary.antigravityCommandToolName: "Bash"
    ]

    /// The command from the hook (never from the screen).
    public let command: String
    public let allow: AntigravityPermissionDialog.Row
    public let deny: AntigravityPermissionDialog.Row
    /// "… always allow in this conversation …". Modelled, never offered
    /// while `CanvasAgentRequest.PersistPolicy.current` keeps session
    /// grants off.
    public let conversation: AntigravityPermissionDialog.Row?

    /// The status messages `agy` may send for `command` of `toolName`, or
    /// `[]` for a tool with no checked label:
    ///
    /// - "Approve Bash", the brief form (`AGY_CLI_OSC7501_MESSAGES=brief`,
    ///   hand capture of `agy` 1.5.20);
    /// - "Approve Bash: <command>", the default form, which the `agy`
    ///   changelog says carries "details such as the pending command"
    ///   (live capture with only `AGY_CLI_OSC7501=on`: "Approve Bash: date
    ///   > b.txt").
    ///
    /// A detailed message that names another command never matches.
    public static func statusMessages(toolName: String, command: String) -> [String] {
        guard let label = toolLabels[toolName] else { return [] }
        return ["Approve \(label)", "Approve \(label): \(command)"]
    }

    /// The match, or `nil` unless all of these hold:
    ///
    /// - the status is a permission question with an exact message;
    /// - the hook event is an Antigravity `PreToolUse` of `run_command` with
    ///   a whole command (`isComplete`);
    /// - the message is one of `statusMessages` for that command: the brief
    ///   "Approve Bash", or "Approve Bash: <that command>";
    /// - the screen shows the command dialog for that command, with one
    ///   allow-once and one deny-once row. With the brief message, the hook
    ///   and this fresh screen read are what name the command.
    public static func match(
        status: AntigravityTerminalStatus, event: AgentHookEvent,
        dialog: AntigravityPermissionDialog?
    ) -> AntigravityPermissionMatch? {
        guard status.isPermission, status.messageIsExact, let message = status.message,
            event.provider == .agy,
            event.hookEventName == AgentHookAntigravityInput.answerEventName,
            let toolName = event.toolName, let summary = event.requestSummary,
            summary.classification == .command, summary.isComplete,
            let command = summary.command,
            statusMessages(toolName: toolName, command: command).contains(message),
            let dialog, dialog.shows(command: command),
            let allow = dialog.row(.allowOnce), let deny = dialog.row(.denyOnce)
        else { return nil }
        return AntigravityPermissionMatch(
            command: command, allow: allow, deny: deny, conversation: dialog.row(.conversation))
    }
}
