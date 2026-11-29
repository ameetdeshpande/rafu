import Foundation
import RafuCore
import Testing

@testable import RafuApp

private let executable = URL(fileURLWithPath: "/opt/tools/bin/claude")

/// No test here mounts the terminal view, so no PTY starts (the forkpty hang
/// in parallel runs).
@MainActor
@Suite("Agent profile sign-in terminal")
struct AgentProfileSignInTerminalTests {
    private func temporaryRoot() throws -> URL {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("rafu-sign-in-tests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        return root
    }

    @Test(
        "The spec has the executable, the arguments, an empty working folder and one folder variable"
    )
    func specification() throws {
        let root = try temporaryRoot()
        defer { try? FileManager.default.removeItem(at: root) }
        let terminal = try AgentProfileSignInTerminal.make(
            kind: .claude, folder: "/Users/tester/.claude-personal",
            action: .signIn(.subscription), executableURL: executable, temporaryRoot: root)
        defer { terminal.close() }
        let spec = terminal.spec

        #expect(spec.executableURL == executable)
        #expect(spec.executableURL.path.hasPrefix("/"))
        #expect(spec.arguments == ["auth", "login", "--claudeai"])
        #expect(spec.agentProvider == nil)
        #expect(spec.currentDirectoryPath == terminal.workingFolder.path)
        #expect(AgentProfileStore.folderExists(spec.currentDirectoryPath))
        #expect(
            try FileManager.default.contentsOfDirectory(atPath: spec.currentDirectoryPath).isEmpty)
        // The Agent Terminal's curated PATH plus exactly one profile variable.
        #expect(Set(spec.environment.keys) == ["PATH", "CLAUDE_CONFIG_DIR"])
        #expect(spec.environment["CLAUDE_CONFIG_DIR"] == "/Users/tester/.claude-personal")
        #expect(spec.environment["PATH"]?.hasPrefix("/opt/tools/bin:") == true)
        // The merged launch environment has no provider variable.
        let launch = spec.resolvedLaunch()
        for entry in launch.environment ?? [] {
            #expect(!entry.hasPrefix("ANTHROPIC_"))
            #expect(!entry.hasPrefix("OPENAI_"))
            #expect(!entry.hasPrefix("CODEX_HOME="))
        }
        #expect(terminal.controller.status == .idle)
    }

    @Test("The default account adds no folder variable")
    func defaultAccount() {
        let spec = AgentProfileSignInTerminal.specification(
            kind: .codex, executableURL: URL(fileURLWithPath: "/opt/homebrew/bin/codex"),
            arguments: ["login"], folder: nil, workingFolder: "/tmp/x")
        #expect(Set(spec.environment.keys) == ["PATH"])
    }

    @Test("Sign out runs the logout arguments with the folder variable")
    func signOut() throws {
        let root = try temporaryRoot()
        defer { try? FileManager.default.removeItem(at: root) }
        let terminal = try AgentProfileSignInTerminal.make(
            kind: .codex, folder: "/Users/tester/.codex-team", action: .signOut,
            executableURL: URL(fileURLWithPath: "/opt/homebrew/bin/codex"), temporaryRoot: root)
        defer { terminal.close() }
        #expect(terminal.spec.arguments == ["logout"])
        #expect(terminal.spec.environment["CODEX_HOME"] == "/Users/tester/.codex-team")
    }

    @Test("The working folder is gone after close")
    func closeRemovesFolder() throws {
        let root = try temporaryRoot()
        defer { try? FileManager.default.removeItem(at: root) }
        let terminal = try AgentProfileSignInTerminal.make(
            kind: .claude, folder: nil, action: .signIn(nil), executableURL: executable,
            temporaryRoot: root)
        let path = terminal.workingFolder.path
        #expect(FileManager.default.fileExists(atPath: path))
        terminal.close()
        terminal.close()
        #expect(!FileManager.default.fileExists(atPath: path))
    }

    @Test("No executable or an API key flow makes no folder")
    func refusals() throws {
        let root = try temporaryRoot()
        defer { try? FileManager.default.removeItem(at: root) }
        #expect(throws: AgentProfileSignInTerminal.Failure.notInstalled) {
            try AgentProfileSignInTerminal.make(
                kind: .claude, folder: nil, action: .signIn(nil), executableURL: nil,
                temporaryRoot: root)
        }
        #expect(throws: AgentProfileSignInTerminal.Failure.flowNotStarted) {
            try AgentProfileSignInTerminal.make(
                kind: .codex, folder: nil, action: .signIn(.apiKey), executableURL: executable,
                temporaryRoot: root)
        }
        #expect(try FileManager.default.contentsOfDirectory(atPath: root.path).isEmpty)
    }
}
