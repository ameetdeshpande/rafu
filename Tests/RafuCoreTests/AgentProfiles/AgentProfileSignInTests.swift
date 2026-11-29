import Foundation
import Testing

@testable import RafuCore

@Suite("Agent profile sign-in commands")
struct AgentProfileSignInTests {
    @Test(
        "Each sign-in kind gives the checked flags",
        arguments: [
            (AgentProfileKind.claude, AgentProfileSignInKind?.none, ["auth", "login"]),
            (.claude, .subscription, ["auth", "login", "--claudeai"]),
            (.claude, .console, ["auth", "login", "--console"]),
            (.claude, .singleSignOn, ["auth", "login", "--sso"]),
            (.claude, .gateway, []),
            (.codex, nil, ["login"]),
            (.codex, .chatGPT, ["login"]),
            (.codex, .chatGPTDeviceCode, ["login", "--device-auth"]),
        ])
    func loginArguments(
        kind: AgentProfileKind, signIn: AgentProfileSignInKind?, expected: [String]
    ) {
        #expect(AgentProfileSignIn.loginArguments(kind: kind, signIn: signIn) == expected)
    }

    @Test("Rafu never starts the Codex API key sign-in")
    func apiKeyIsNotStarted() {
        #expect(AgentProfileSignIn.loginArguments(kind: .codex, signIn: .apiKey) == nil)
        let all = AgentProfileSignInKind.allCases.compactMap {
            AgentProfileSignIn.loginArguments(kind: .codex, signIn: $0)
        }
        #expect(!all.contains { $0.contains("--with-api-key") })
    }

    @Test("A sign-in kind of the other agent gives no command")
    func otherAgentKind() {
        #expect(AgentProfileSignIn.loginArguments(kind: .claude, signIn: .chatGPT) == nil)
        #expect(AgentProfileSignIn.loginArguments(kind: .codex, signIn: .subscription) == nil)
    }

    @Test("Sign out uses the CLI's own command")
    func logoutArguments() {
        #expect(AgentProfileSignIn.logoutArguments(kind: .claude) == ["auth", "logout"])
        #expect(AgentProfileSignIn.logoutArguments(kind: .codex) == ["logout"])
    }

    @Test("The command words name the command and the folder variable")
    func commandWords() {
        let words = AgentProfileSignIn.commandWords(
            kind: .claude, arguments: ["auth", "login", "--claudeai"],
            folder: "/Users/tester/.claude-personal", home: "/Users/tester")
        #expect(
            words
                == "Rafu runs: claude auth login --claudeai with CLAUDE_CONFIG_DIR set to ~/.claude-personal"
        )
        let defaultWords = AgentProfileSignIn.commandWords(
            kind: .codex, arguments: ["login"], folder: nil, home: "/Users/tester")
        #expect(defaultWords == "Rafu runs: codex login")
    }

    @Test("The API key command is text for the user's own terminal")
    func apiKeyCommand() {
        #expect(
            AgentProfileSignIn.apiKeyCommand(
                folder: "/Users/tester/.codex-ci", home: "/Users/tester")
                == "CODEX_HOME=~/.codex-ci codex login --with-api-key")
    }

    @Test("The create sheet offers each agent's own sign-in kinds")
    func choices() {
        #expect(
            AgentProfileSignIn.choices(for: .claude)
                == [.subscription, .console, .singleSignOn, .gateway])
        #expect(AgentProfileSignIn.choices(for: .codex) == [.chatGPT, .chatGPTDeviceCode, .apiKey])
    }

    @Test("A path outside the home folder is not abbreviated")
    func abbreviated() {
        #expect(
            AgentProfileSignIn.abbreviated("/Volumes/x/.claude-a", home: "/Users/t")
                == "/Volumes/x/.claude-a")
        #expect(
            AgentProfileSignIn.abbreviated("/Users/tester2/.claude", home: "/Users/tester")
                == "/Users/tester2/.claude")
        #expect(
            AgentProfileSignIn.abbreviated("/Users/tester/.claude", home: "/Users/tester/")
                == "~/.claude")
    }
}
