import Foundation
import Testing

@testable import RafuCore

private let home = "/Users/tester"

private func scan(_ text: String) -> AgentProfileLauncherScanResult {
    AgentProfileLauncherScan.scan(Data(text.utf8), home: home)
}

@Suite("Agent profile launcher scan")
struct AgentProfileLauncherScanTests {
    @Test("The usual launcher shape gives the folder, the unset names and exec by name")
    func usualShape() {
        let result = scan(
            """
            #!/bin/zsh
            # Personal account
            export CLAUDE_CONFIG_DIR="$HOME/.claude-personal"
            unset ANTHROPIC_BASE_URL ANTHROPIC_AUTH_TOKEN
            exec claude "$@"
            """)
        #expect(result.folder == .found(kind: .claude, path: "/Users/tester/.claude-personal"))
        #expect(result.unsetNames == ["ANTHROPIC_BASE_URL", "ANTHROPIC_AUTH_TOKEN"])
        #expect(result.execsByName)
        #expect(!result.execsByPath)
    }

    @Test(
        "Home forms expand; other forms are kept as written",
        arguments: [
            ("CODEX_HOME=~/.codex-work", "/Users/tester/.codex-work"),
            ("export CODEX_HOME=${HOME}/.codex-work", "/Users/tester/.codex-work"),
            ("export CLAUDE_CONFIG_DIR='/opt/acct/.claude-x'", "/opt/acct/.claude-x"),
            ("CLAUDE_CONFIG_DIR=/Users/tester/.claude-y/ # comment", "/Users/tester/.claude-y"),
        ])
    func expansions(line: String, path: String) {
        guard case .found(_, let found) = scan(line).folder else {
            Issue.record("No folder for \(line)")
            return
        }
        #expect(found == path)
    }

    @Test(
        "A value with another expansion is not understood",
        arguments: [
            "export CLAUDE_CONFIG_DIR=\"$(pwd)/.claude-x\"",
            "export CLAUDE_CONFIG_DIR=`pwd`/.claude-x",
            "export CLAUDE_CONFIG_DIR=\"$OTHER/.claude-x\"",
            "export CLAUDE_CONFIG_DIR=\"$HOMEDIR/.claude-x\"",
            "export CLAUDE_CONFIG_DIR='$HOME/.claude-x'",
            "export CLAUDE_CONFIG_DIR=\"~/.claude-x\"",
            "export CLAUDE_CONFIG_DIR=\"$HOME/.claude-x",
            "export CLAUDE_CONFIG_DIR=relative/.claude-x",
            "export CLAUDE_CONFIG_DIR=\"$HOME/.claude-x\"; echo hi",
        ])
    func notUnderstood(line: String) {
        #expect(scan(line).folder == .notUnderstood)
    }

    @Test("Two folder lines are not understood")
    func twoFolderLines() {
        let result = scan("CLAUDE_CONFIG_DIR=/a/.claude-1\nCLAUDE_CONFIG_DIR=/a/.claude-2\n")
        #expect(result.folder == .notUnderstood)
    }

    @Test("An absolute exec is exec by path")
    func absoluteExec() {
        let result = scan(
            "CODEX_HOME=~/.codex-a\nexec /Users/x/.local/bin/codex --full-auto \"$@\"")
        #expect(result.execsByPath)
        #expect(!result.execsByName)
        #expect(result.folder == .found(kind: .codex, path: "/Users/tester/.codex-a"))
    }

    @Test("A key in the file never reaches the result")
    func secretIsNotKept() {
        let result = scan(
            """
            export ANTHROPIC_API_KEY=sk-ant-secret-value
            export CLAUDE_CONFIG_DIR="$HOME/.claude-bedrock"
            unset sk-ant-other OPENAI_API_KEY
            exec claude
            """)
        #expect(!String(describing: result).contains("sk-"))
        #expect(result.unsetNames == ["OPENAI_API_KEY"])
        #expect(result.folder == .found(kind: .claude, path: "/Users/tester/.claude-bedrock"))
    }

    @Test("Only the first 4,096 bytes are read")
    func cutAtLimit() {
        let padding = "# " + String(repeating: "x", count: 4_990) + "\n"
        let text = padding + "export CLAUDE_CONFIG_DIR=/Users/tester/.claude-late\n"
        #expect(text.utf8.count > 5_000)
        #expect(scan(text).folder == .absent)
    }

    @Test("A binary input gives an empty result")
    func binaryInput() {
        var data = Data("export CLAUDE_CONFIG_DIR=/a/.claude-b\n".utf8)
        data.append(contentsOf: [0x00, 0xFF, 0xFE])
        #expect(AgentProfileLauncherScan.scan(data, home: home) == .empty)
        #expect(AgentProfileLauncherScan.scan(Data([0xC3, 0x28, 0x41]), home: home) == .empty)
    }

    @Test("At most 32 unset names, each a variable name")
    func unsetLimit() {
        let names = (0..<40).map { "NAME_\($0)" }.joined(separator: " ")
        let result = scan("unset \(names) lower-case")
        #expect(result.unsetNames.count == 32)
        #expect(result.unsetNames.allSatisfy { $0.hasPrefix("NAME_") })
    }

    @Test("A launcher file name gives the kind and the name")
    func kindAndName() {
        #expect(AgentProfileLauncherScan.kindAndName(fileName: "claude-personal")?.1 == "Personal")
        #expect(AgentProfileLauncherScan.kindAndName(fileName: "codex-work")?.0 == .codex)
        #expect(AgentProfileLauncherScan.kindAndName(fileName: "claude") == nil)
        #expect(AgentProfileLauncherScan.kindAndName(fileName: "claude-") == nil)
        #expect(AgentProfileLauncherScan.kindAndName(fileName: "other-x") == nil)
    }
}
