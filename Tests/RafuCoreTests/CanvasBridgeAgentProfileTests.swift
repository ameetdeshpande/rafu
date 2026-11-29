import Foundation
import Synchronization
import Testing

@testable import RafuCore

@Suite("Agent profile in the Ensemble launcher")
struct CanvasBridgeAgentProfileTests {
    private static let bridge: [String: String] = [
        "RAFU_CANVAS_TOKEN": "test-token", "RAFU_CANVAS_SOCKET": "/private/test.sock",
    ]

    private static let personal = CanvasBridgeAgentProfile(
        state: .profile, name: "Personal", configDirectory: "/Users/u/.claude-personal",
        removes: AgentProfileKind.claude.removedVariables)

    private static func answering(_ answer: CanvasBridgeAgentProfile?)
        -> @Sendable (CanvasBridgeRequest) throws -> CanvasBridgeResponse
    {
        { _ in CanvasBridgeResponse(agentProfile: answer) }
    }

    private struct ExchangeFailed: Error {}

    @Test("The answer none leaves every key of the environment unchanged")
    func noneKeepsEnvironment() throws {
        let environment = Self.bridge.merging([
            "PATH": "/usr/bin", "ANTHROPIC_API_KEY": "k", "CLAUDE_CONFIG_DIR": "/Users/u/.mine",
            "HOME": "/Users/u",
        ]) { _, new in new }
        for provider in ["claude", "codex"] {
            let result = try CanvasBridgeLaunch.profiledEnvironment(
                provider: provider, environment: environment,
                exchange: Self.answering(.defaultAccount),
                report: { _ in Issue.record("no line for none") })
            #expect(result == environment)
        }
    }

    @Test(
        "A profile applies to every start, also commands that do not attach",
        arguments: [["claude"], ["claude", "auth", "login"], ["claude", "-p", "x"]])
    func claudeProfileApplies(_ command: [String]) throws {
        let environment = Self.bridge.merging([
            "ANTHROPIC_BASE_URL": "https://gateway", "ANTHROPIC_API_KEY": "k",
            "CLAUDE_CODE_OAUTH_TOKEN": "t", "ANTHROPIC_MODEL": "m", "CODEX_HOME": "/c",
        ]) { _, new in new }
        let provider = command[0]
        let result = try CanvasBridgeLaunch.profiledEnvironment(
            provider: provider, environment: environment, exchange: Self.answering(Self.personal),
            report: { _ in })
        #expect(result["CLAUDE_CONFIG_DIR"] == "/Users/u/.claude-personal")
        for name in AgentProfileKind.claude.removedVariables { #expect(result[name] == nil) }
        #expect(result["ANTHROPIC_MODEL"] == "m")
        #expect(result["CODEX_HOME"] == "/c")
        #expect(result["RAFU_CANVAS_TOKEN"] == "test-token")
    }

    @Test("A Codex profile sets CODEX_HOME, also for codex login", arguments: [[], ["login"]])
    func codexProfileApplies(_ arguments: [String]) throws {
        let answer = CanvasBridgeAgentProfile(
            state: .profile, name: "Work", configDirectory: "/Users/u/.codex-work",
            removes: AgentProfileKind.codex.removedVariables)
        let environment = Self.bridge.merging([
            "OPENAI_API_KEY": "k", "OPENAI_BASE_URL": "u", "CLAUDE_CONFIG_DIR": "/x",
        ]) { _, new in new }
        let result = try CanvasBridgeLaunch.profiledEnvironment(
            provider: "codex", environment: environment, exchange: Self.answering(answer),
            report: { _ in })
        #expect(result["CODEX_HOME"] == "/Users/u/.codex-work")
        #expect(result["OPENAI_API_KEY"] == nil)
        #expect(result["OPENAI_BASE_URL"] == nil)
        #expect(result["CLAUDE_CONFIG_DIR"] == "/x")
    }

    @Test("A name in removes that is not in the fixed list stays")
    func removeListIsBounded() throws {
        var answer = Self.personal
        answer.removes = ["PATH", "HOME", "ANTHROPIC_API_KEY"]
        let environment = Self.bridge.merging([
            "PATH": "/usr/bin", "HOME": "/Users/u", "ANTHROPIC_API_KEY": "k",
        ]) { _, new in new }
        let result = try CanvasBridgeLaunch.applying(
            answer, provider: "claude", to: environment)
        #expect(result["PATH"] == "/usr/bin")
        #expect(result["HOME"] == "/Users/u")
        #expect(result["ANTHROPIC_API_KEY"] == nil)
    }

    @Test("The folder text is passed exactly as stored")
    func folderTextIsExact() throws {
        var answer = Self.personal
        answer.configDirectory = "/Users/u/./odd path/../.claude-x"
        let result = try CanvasBridgeLaunch.applying(answer, provider: "claude", to: [:])
        #expect(result["CLAUDE_CONFIG_DIR"] == "/Users/u/./odd path/../.claude-x")
    }

    @Test("A hand-typed launcher's other folder gives one line that names the profile")
    func otherIncomingFolderIsReported() throws {
        let lines = Mutex<[String]>([])
        _ = try CanvasBridgeLaunch.applying(
            Self.personal, provider: "claude", to: ["CLAUDE_CONFIG_DIR": "/Users/u/.claude-work"],
            report: { line in lines.withLock { $0.append(line) } })
        #expect(lines.withLock { $0 } == ["Rafu: This node uses the profile Personal."])
        lines.withLock { $0 = [] }
        _ = try CanvasBridgeLaunch.applying(
            Self.personal, provider: "claude",
            to: ["CLAUDE_CONFIG_DIR": "/Users/u/.claude-personal"],
            report: { line in lines.withLock { $0.append(line) } })
        #expect(lines.withLock { $0 }.isEmpty)
    }

    @Test("A missing profile throws, so no executable is resolved")
    func missingRefuses() {
        let planned = Mutex(false)
        #expect(throws: CanvasBridgeLaunch.LaunchError.profileUnavailable) {
            let environment = try CanvasBridgeLaunch.profiledEnvironment(
                provider: "claude", environment: Self.bridge,
                exchange: Self.answering(.missing), report: { _ in })
            planned.withLock { $0 = true }
            _ = try CanvasBridgeLaunch.plan(
                provider: "claude", arguments: [], environment: environment)
        }
        #expect(!planned.withLock { $0 })
    }

    @Test("A profile answer with no folder refuses")
    func profileWithoutFolderRefuses() {
        #expect(throws: CanvasBridgeLaunch.LaunchError.profileUnavailable) {
            try CanvasBridgeLaunch.applying(
                CanvasBridgeAgentProfile(state: .profile, name: "X"), provider: "claude", to: [:])
        }
    }

    @Test("Two failed exchanges refuse; one failure then an answer starts")
    func retryOnce() throws {
        let calls = Mutex(0)
        #expect(throws: CanvasBridgeLaunch.LaunchError.noAnswer) {
            try CanvasBridgeLaunch.profileAnswer(
                provider: "claude", environment: Self.bridge,
                exchange: { _ in
                    calls.withLock { $0 += 1 }
                    throw ExchangeFailed()
                })
        }
        #expect(calls.withLock { $0 } == 2)
        calls.withLock { $0 = 0 }
        let answer = try CanvasBridgeLaunch.profileAnswer(
            provider: "codex", environment: Self.bridge,
            exchange: { request in
                let count = calls.withLock {
                    $0 += 1
                    return $0
                }
                #expect(request.operation == CanvasBridgeAgentProfile.profileOperation)
                #expect(request.provider == "codex")
                if count == 1 { throw ExchangeFailed() }
                return CanvasBridgeResponse(agentProfile: .defaultAccount)
            })
        #expect(answer == .defaultAccount)
        #expect(calls.withLock { $0 } == 2)
    }

    @Test("A refusal or a response with no answer refuses")
    func refusalRefuses() {
        #expect(throws: CanvasBridgeLaunch.LaunchError.profileUnavailable) {
            try CanvasBridgeLaunch.profileAnswer(
                provider: "claude", environment: Self.bridge,
                exchange: { _ in CanvasBridgeResponse(error: "no") })
        }
        #expect(throws: CanvasBridgeLaunch.LaunchError.profileUnavailable) {
            try CanvasBridgeLaunch.profileAnswer(
                provider: "claude", environment: Self.bridge, exchange: Self.answering(nil))
        }
    }

    @Test("With no bridge token, or for agy, the answer is none and no exchange runs")
    func noTokenNoExchange() throws {
        let exchange: (CanvasBridgeRequest) throws -> CanvasBridgeResponse = { _ in
            Issue.record("no exchange")
            throw ExchangeFailed()
        }
        #expect(
            try CanvasBridgeLaunch.profileAnswer(
                provider: "claude", environment: ["PATH": "/usr/bin"], exchange: exchange)
                == .defaultAccount)
        #expect(
            try CanvasBridgeLaunch.profileAnswer(
                provider: "agy", environment: Self.bridge, exchange: exchange) == .defaultAccount)
    }

    @Test("Each refusal line has no path and no token")
    func refusalTextIsPlain() {
        let notices = [
            CanvasBridgeLaunch.profileUnavailableNotice, CanvasBridgeLaunch.noAnswerNotice,
        ]
        for notice in notices {
            #expect(!notice.contains("/"))
            #expect(!notice.contains("test-token"))
        }
    }

    @Test("No answer prints its own line; the profile text stays for a missing profile")
    func noAnswerLineDiffers() {
        #expect(CanvasBridgeLaunch.noAnswerNotice == "Rafu did not answer. Start the agent again.")
        #expect(CanvasBridgeLaunch.noAnswerNotice != CanvasBridgeLaunch.profileUnavailableNotice)
        #expect(CanvasBridgeLaunch.profileUnavailableNotice.contains("Select a profile"))
    }

    @Test("The exchange waits 5 seconds, like the Full access grant")
    func exchangeTimeLimit() {
        #expect(CanvasBridgeLaunch.profileExchangeSeconds == 5)
    }

    @Test("Only an attaching start tells the app to record the profile as in use")
    func attachedFlag() throws {
        let seen = Mutex<[Bool?]>([])
        let record: (CanvasBridgeRequest) throws -> CanvasBridgeResponse = { request in
            seen.withLock { $0.append(request.attached) }
            return CanvasBridgeResponse(agentProfile: .defaultAccount)
        }
        _ = try CanvasBridgeLaunch.profileAnswer(
            provider: "claude", environment: Self.bridge, attaches: true, exchange: record)
        _ = try CanvasBridgeLaunch.profileAnswer(
            provider: "claude", environment: Self.bridge, attaches: false, exchange: record)
        #expect(seen.withLock { $0 } == [true, nil])
        #expect(CanvasBridgeLaunch.shouldAttach(provider: "claude", arguments: []))
        #expect(!CanvasBridgeLaunch.shouldAttach(provider: "claude", arguments: ["--version"]))
    }

    @Test("An old response with no agentProfile key decodes; old peers ignore the new key")
    func protocolIsCompatible() throws {
        let old = Data(#"{"peers":[],"messages":[]}"#.utf8)
        let decoded = try JSONDecoder().decode(CanvasBridgeResponse.self, from: old)
        #expect(decoded.agentProfile == nil)
        struct OldResponse: Decodable {
            var error: String?
            var peers: [CanvasBridgePeer]
            var messages: [CanvasBridgeMessage]
        }
        let new = try JSONEncoder().encode(CanvasBridgeResponse(agentProfile: Self.personal))
        let read = try JSONDecoder().decode(OldResponse.self, from: new)
        #expect(read.error == nil)
        let round = try JSONDecoder().decode(CanvasBridgeResponse.self, from: new)
        #expect(round.agentProfile == Self.personal)
        let bare = try JSONDecoder().decode(
            CanvasBridgeAgentProfile.self, from: Data(#"{"state":"none"}"#.utf8))
        #expect(bare == .defaultAccount)
    }
}
