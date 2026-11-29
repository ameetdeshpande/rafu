import Foundation
import RafuCore
import Testing

@testable import RafuApp

/// A profile in an Agent Terminal: the same environment rules as an
/// Ensemble node, and a missing folder never falls back to Default.
@MainActor
@Suite("Agent Terminal with an agent profile")
struct AgentTerminalProfileTests {
    private static let root = URL(
        fileURLWithPath: "/tmp/rafu-agent-terminal-profile", isDirectory: true)

    private static func option(_ id: ConductorCLIID) -> AgentTerminalOption {
        AgentTerminalOption(
            id: id, displayName: id.displayName, icon: ConductorCLIIcons.icon(for: id),
            availability: .ready(URL(fileURLWithPath: "/usr/local/bin/agent")),
            curatedModels: [], defaultModel: nil, launchVerificationNote: nil)
    }

    private static func profile(_ kind: AgentProfileKind, folder: String) -> AgentProfile {
        AgentProfile(kind: kind, name: "Personal", configDirectory: folder)
    }

    private static func service(existing: Set<String>) -> AgentTerminalLaunchService {
        AgentTerminalLaunchService(workspaceRoot: root, folderExists: { existing.contains($0) })
    }

    private static func noProviderKey(_ environment: [String: String]) -> Bool {
        !environment.keys.contains { $0.hasPrefix("ANTHROPIC_") || $0.hasPrefix("OPENAI_") }
    }

    @Test("Default adds no key and keeps the plain name")
    func defaultAccount() throws {
        let spec = try Self.service(existing: []).specification(
            option: Self.option(.claudeCode), model: nil, startingDirectory: Self.root)
        #expect(Set(spec.environment.keys) == [RafuConductorEnvironment.path])
        #expect(spec.roleBadge == "Claude Code")
        #expect(spec.agentProfileName == nil)
    }

    @Test("A Claude Code profile adds exactly CLAUDE_CONFIG_DIR and names the session")
    func claudeProfile() throws {
        let folder = "/Users/test/.claude-personal"
        let spec = try Self.service(existing: [folder]).specification(
            option: Self.option(.claudeCode), model: nil, startingDirectory: Self.root,
            profile: Self.profile(.claude, folder: folder))
        #expect(Set(spec.environment.keys) == [RafuConductorEnvironment.path, "CLAUDE_CONFIG_DIR"])
        #expect(spec.environment["CLAUDE_CONFIG_DIR"] == folder)
        #expect(Self.noProviderKey(spec.environment))
        #expect(spec.roleBadge == "Claude Code · Personal")
        #expect(spec.resourceAttribution == "Claude Code · Personal (agent terminal)")
        #expect(spec.agentProfileName == "Personal")
        #expect(spec.agentProvider == .claudeCode)
    }

    @Test("A Codex profile adds exactly CODEX_HOME")
    func codexProfile() throws {
        let folder = "/Users/test/.codex-work"
        let spec = try Self.service(existing: [folder]).specification(
            option: Self.option(.codex), model: "gpt-5", startingDirectory: Self.root,
            profile: Self.profile(.codex, folder: folder))
        #expect(Set(spec.environment.keys) == [RafuConductorEnvironment.path, "CODEX_HOME"])
        #expect(spec.environment["CODEX_HOME"] == folder)
        #expect(Self.noProviderKey(spec.environment))
        #expect(spec.arguments == ["--model", "gpt-5"])
    }

    @Test("A missing profile folder fails and never starts with the default account")
    func missingFolder() {
        #expect(throws: AgentTerminalLaunchError.profileFolderMissing) {
            try Self.service(existing: []).specification(
                option: Self.option(.claudeCode), model: nil, startingDirectory: Self.root,
                profile: Self.profile(.claude, folder: "/Users/test/.claude-gone"))
        }
    }

    @Test("A profile of the other agent fails")
    func otherAgent() {
        let folder = "/Users/test/.codex-work"
        #expect(throws: AgentTerminalLaunchError.profileForOtherAgent) {
            try Self.service(existing: [folder]).specification(
                option: Self.option(.claudeCode), model: nil, startingDirectory: Self.root,
                profile: Self.profile(.codex, folder: folder))
        }
        #expect(throws: AgentTerminalLaunchError.profileForOtherAgent) {
            try Self.service(existing: [folder]).specification(
                option: Self.option(.geminiCLI), model: nil, startingDirectory: Self.root,
                profile: Self.profile(.codex, folder: folder))
        }
    }

    @Test("The missing-folder message names the profile and the agent, and no folder")
    func missingFolderMessage() {
        let text = WorkspaceSession.profileFolderMissingMessage(
            agent: "Claude Code", profile: "Personal")
        #expect(text.contains("Personal"))
        #expect(text.contains("did not start Claude Code"))
        #expect(!text.contains("/"))
    }
}
