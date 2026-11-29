import Foundation

/// What Rafu reads from one launcher script, such as `~/.local/bin/claude-work`.
///
/// A launcher can hold a secret (an exported API key), so the result keeps
/// only three facts: the account folder, the names after `unset`, and how the
/// last line starts the agent. The type has no field that can hold another
/// line of the file or the value of another variable.
public nonisolated struct AgentProfileLauncherScanResult: Equatable, Sendable {
    public enum Folder: Equatable, Sendable {
        /// No line sets `CLAUDE_CONFIG_DIR` or `CODEX_HOME`.
        case absent
        /// The absolute folder, after `$HOME`, `${HOME}` or a leading `~`.
        case found(kind: AgentProfileKind, path: String)
        /// A line sets the variable, but the value uses a shell feature Rafu
        /// does not read (another variable, a command, a quote it cannot end).
        case notUnderstood
    }

    public let folder: Folder
    /// Variable names only, each `[A-Z_][A-Z0-9_]*`, at most 32.
    public let unsetNames: [String]
    /// The last command is `exec claude …` or `exec codex …`.
    public let execsByName: Bool
    /// The last command is `exec /some/path/claude …` (or `codex`).
    public let execsByPath: Bool

    public static let empty = AgentProfileLauncherScanResult(
        folder: .absent, unsetNames: [], execsByName: false, execsByPath: false)

    public init(folder: Folder, unsetNames: [String], execsByName: Bool, execsByPath: Bool) {
        self.folder = folder
        self.unsetNames = unsetNames
        self.execsByName = execsByName
        self.execsByPath = execsByPath
    }
}

public nonisolated enum AgentProfileLauncherScan {
    public static let maximumBytes = 4_096
    public static let maximumUnsetNames = 32

    /// The kind and suggested profile name of a launcher file name:
    /// `claude-personal` → Claude Code, "Personal". `nil` for another name.
    public static func kindAndName(fileName: String) -> (AgentProfileKind, String)? {
        for kind in AgentProfileKind.allCases {
            let prefix = AgentProfileSignIn.commandName(of: kind) + "-"
            guard fileName.hasPrefix(prefix), fileName.count > prefix.count else { continue }
            let suffix = String(fileName.dropFirst(prefix.count))
            return (kind, suffix.prefix(1).uppercased() + suffix.dropFirst())
        }
        return nil
    }

    /// Reads at most `maximumBytes` of `data`. A file with a NUL byte or text
    /// that is not UTF-8 gives `.empty`.
    public static func scan(_ data: Data, home: String) -> AgentProfileLauncherScanResult {
        let bytes = data.prefix(maximumBytes)
        guard !bytes.contains(0), let text = decodeUTF8(bytes) else { return .empty }
        return scan(text: text, home: home)
    }

    static func scan(text: String, home: String) -> AgentProfileLauncherScanResult {
        var folder: AgentProfileLauncherScanResult.Folder = .absent
        var unsetNames: [String] = []
        var lastCommand: [Substring] = []

        for rawLine in text.split(whereSeparator: \.isNewline) {
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            guard !line.isEmpty, !line.hasPrefix("#") else { continue }
            let words = line.split(whereSeparator: { $0 == " " || $0 == "\t" })
            lastCommand = words

            if let found = folderAssignment(line, home: home) {
                // Two lines that set the folder: Rafu cannot tell which one
                // counts.
                folder = folder == .absent ? found : .notUnderstood
                continue
            }
            if words.first == "unset" {
                for word in words.dropFirst() {
                    let name = word.hasSuffix(";") ? word.dropLast() : word
                    guard unsetNames.count < maximumUnsetNames, isVariableName(name),
                        !unsetNames.contains(String(name))
                    else { continue }
                    unsetNames.append(String(name))
                }
            }
        }

        var execsByName = false
        var execsByPath = false
        if lastCommand.first == "exec", lastCommand.count >= 2 {
            let target = lastCommand[1]
            let names = AgentProfileKind.allCases.map(AgentProfileSignIn.commandName(of:))
            if names.contains(String(target)) {
                execsByName = true
            } else if target.contains("/"),
                let base = target.split(separator: "/").last, names.contains(String(base))
            {
                execsByPath = true
            }
        }
        return AgentProfileLauncherScanResult(
            folder: folder, unsetNames: unsetNames, execsByName: execsByName,
            execsByPath: execsByPath)
    }

    // MARK: - Folder line

    /// `nil` when the line does not set a folder variable.
    private static func folderAssignment(_ line: String, home: String)
        -> AgentProfileLauncherScanResult.Folder?
    {
        var rest = Substring(line)
        if rest.hasPrefix("export ") || rest.hasPrefix("export\t") {
            rest = rest.dropFirst("export".count).drop(while: { $0 == " " || $0 == "\t" })
        }
        guard
            let kind = AgentProfileKind.allCases.first(where: {
                rest.hasPrefix($0.folderVariable + "=")
            })
        else { return nil }
        rest = rest.dropFirst(kind.folderVariable.count + 1)
        guard let path = value(rest, home: home) else { return .notUnderstood }
        return .found(kind: kind, path: path)
    }

    /// The expanded absolute path of one assignment value, or `nil` when Rafu
    /// does not understand it.
    private static func value(_ text: Substring, home: String) -> String? {
        let raw: Substring
        let quote: Character?
        let tail: Substring
        if let first = text.first, first == "\"" || first == "'" {
            let body = text.dropFirst()
            guard let end = body.firstIndex(of: first) else { return nil }
            raw = body[..<end]
            quote = first
            tail = body[body.index(after: end)...]
        } else {
            let end = text.firstIndex(where: { $0 == " " || $0 == "\t" }) ?? text.endIndex
            raw = text[..<end]
            quote = nil
            tail = text[end...]
        }
        // After the value: nothing, or a comment.
        let trimmedTail = tail.trimmingCharacters(in: .whitespaces)
        guard trimmedTail.isEmpty || trimmedTail.hasPrefix("#") else { return nil }
        guard !raw.isEmpty, !raw.contains("`"), !raw.contains("\\") else { return nil }

        var expanded: String
        switch quote {
        case "'":
            // A single-quoted value is literal: no expansion at all.
            guard !raw.contains("$") else { return nil }
            expanded = String(raw)
        default:
            guard let withHome = expandingHome(raw, home: home, allowsTilde: quote == nil) else {
                return nil
            }
            expanded = withHome
        }
        guard expanded.hasPrefix("/"),
            expanded.utf8.count <= AgentProfileValidation.maximumFolderBytes,
            !expanded.unicodeScalars.contains(where: {
                $0.properties.generalCategory == .control
            })
        else { return nil }
        while expanded.count > 1, expanded.hasSuffix("/") { expanded.removeLast() }
        return expanded
    }

    /// Replaces `$HOME`, `${HOME}` and (when unquoted) a leading `~`. Any
    /// other `$` makes the value not understood.
    private static func expandingHome(_ raw: Substring, home: String, allowsTilde: Bool) -> String?
    {
        var homePath = Substring(home)
        while homePath.hasSuffix("/") { homePath = homePath.dropLast() }
        var text = raw
        var result = ""
        if allowsTilde, text == "~" || text.hasPrefix("~/") {
            result = String(homePath)
            text = text.dropFirst()
        }
        while let dollar = text.firstIndex(of: "$") {
            result += text[..<dollar]
            let after = text[text.index(after: dollar)...]
            if after.hasPrefix("{HOME}") {
                result += homePath
                text = after.dropFirst("{HOME}".count)
            } else if after.hasPrefix("HOME") {
                let next = after.dropFirst("HOME".count)
                // `$HOMEDIR` is another variable.
                if let character = next.first,
                    character == "_" || character.isLetter
                        || character.isNumber
                {
                    return nil
                }
                result += homePath
                text = next
            } else {
                return nil
            }
        }
        result += text
        return result
    }

    private static func isVariableName(_ word: Substring) -> Bool {
        guard let first = word.utf8.first,
            (first >= 0x41 && first <= 0x5A) || first == 0x5F
        else { return false }
        return word.utf8.allSatisfy { byte in
            (byte >= 0x41 && byte <= 0x5A) || (byte >= 0x30 && byte <= 0x39) || byte == 0x5F
        }
    }

    /// Strict UTF-8. A cut at 4 KiB can split the last character, so up to
    /// three end bytes may go.
    private static func decodeUTF8(_ bytes: Data) -> String? {
        for drop in 0...min(3, bytes.count) {
            if let text = String(bytes: bytes.dropLast(drop), encoding: .utf8) { return text }
        }
        return nil
    }
}
