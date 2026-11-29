import Foundation

/// The voice tools for answering agent requests from the Up next row: list
/// the requests that wait, and answer one with Allow or Deny after the user
/// allows a Confirm card that shows the whole request (the amendment about
/// voice in the decision record about answering agent requests from the Up
/// next row, ADR 0042). Voice never gives a lasting grant ("Allow for this
/// session", a remember choice) and never answers a request that only the
/// terminal can answer. The runner is `VoiceToolExecutor.runRequestTool`.
public nonisolated enum VoiceRequestTools {
    public static let listName = "agent_requests"
    public static let answerName = "agent_request_answer"

    /// The most requests `agent_requests` lists, and the most terminal titles
    /// an error names.
    public static let maxListed = 8
    /// The longest terminal title that voice says or shows (one line).
    public static let titleLimit = 80

    public static let area = VoiceToolArea(
        id: "requests",
        tools: [
            VoiceToolSchema.tool(
                listName,
                "List the agent requests that wait for approval in Rafu's Up next row: for each "
                    + "the agent, the terminal title, the kind and whether voice can answer it. "
                    + "It never gives the text of a request. Read-only."),
            VoiceToolSchema.tool(
                answerName,
                "Allow or deny the agent request that waits in one terminal. Rafu shows a Confirm "
                    + "card with the whole request, and the user must allow it. Call it only when "
                    + "the user says to allow or deny. It cannot allow for a session or always.",
                [
                    "answer": VoiceToolSchema.property(
                        "string", "allow or deny.", ["enum": ["allow", "deny"]]),
                    "terminal": VoiceToolSchema.property(
                        "string",
                        "Optional. The terminal title from agent_requests. Needed when more than "
                            + "one terminal waits."),
                ], required: ["answer"]),
        ],
        risks: [listName: .read, answerName: .sensitive],
        personaRules: """
            Agent requests: call agent_request_answer only when the user says to allow or deny \
            a request that waits. Rafu shows a Confirm card with the whole request; you do not \
            know its text, so never guess it or say what it is. If more than one terminal \
            waits, ask which one. You cannot allow for a session or always: say so. A request \
            that voice cannot answer must be answered in Rafu's Up next row or in the terminal.
            """)
}

/// What a Confirm card for one agent request shows, and whether the card can
/// show the whole request at all. Pure: one request in, lines out. The lines
/// come from the same fields as the Up next row and the approval peek (the
/// command or the tool arguments, the tool identity, the folder, the reason
/// and the permission lines), so the card and the row show the same thing.
/// The card has no room for more, and a cut is silent; so a request that does
/// not fit is not answered by voice (`nil`), never cut.
public nonisolated enum VoiceRequestCard {
    /// The card adds one line for the terminal, and its summary holds 8.
    public static let maxLines = 7
    public static let maxLineCharacters = 240
    /// Columns that one line of the card wraps at, on the safe (narrow) side.
    public static let wrapColumns = 44
    /// The most lines the whole summary takes after wrapping, so the sheet
    /// shows all of it.
    public static let maxWrappedLines = 14

    /// The lines a person needs to see the whole request, or `nil` when voice
    /// cannot answer it: it needs the terminal, it is a question, a plan, a
    /// notice or a file change, or its text does not fit the card exactly.
    public static func lines(for request: CanvasAgentRequest) -> [String]? {
        guard !request.terminalOnly else { return nil }
        var lines: [String] = []
        switch request.kind {
        case .toolCall:
            // The tool identity first (the row's header), then the arguments.
            guard let reason = request.reason, !reason.isEmpty,
                let command = request.command, !command.isEmpty
            else { return nil }
            lines += split(reason)
            lines += split(command)
        case .command:
            guard let command = request.command, !command.isEmpty else { return nil }
            lines += split(command)
        case .permissions:
            break
        case .fileChange, .userInput, .plan, .notice:
            return nil
        }
        if let cwd = request.cwd, !cwd.isEmpty { lines.append("In \(cwd)") }
        if request.kind != .toolCall, let reason = request.reason, !reason.isEmpty {
            lines += split(reason)
        }
        lines += request.permissions
        // Nothing to read means nothing a person could allow knowingly.
        guard !lines.isEmpty, lines.count <= maxLines else { return nil }
        var wrapped = 0
        for line in lines {
            guard line.unicodeScalars.count <= maxLineCharacters,
                CanvasAgentText.singleLine(line, limit: maxLineCharacters) == line
            else { return nil }
            wrapped += wrappedLines(line)
        }
        return wrapped <= maxWrappedLines ? lines : nil
    }

    /// Splits at line breaks and keeps empty lines, so a blank line shows.
    static func split(_ text: String) -> [String] {
        text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline).map(String.init)
    }

    /// The lines one card line takes: at least 1. An ASCII character counts 1
    /// column and any other character 2 (wide characters are over-counted).
    static func wrappedLines(_ line: String) -> Int {
        let columns = line.unicodeScalars.reduce(0) { $0 + ($1.isASCII ? 1 : 2) }
        return max(1, (columns + wrapColumns - 1) / wrapColumns)
    }

    /// One terminal title as voice says and shows it: one line, at most
    /// `VoiceRequestTools.titleLimit` characters.
    public static func displayTitle(_ title: String) -> String {
        CanvasAgentText.singleLine(title, limit: VoiceRequestTools.titleLimit)
    }
}
