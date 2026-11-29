import Foundation
import Testing

@testable import RafuCore

@Suite("Antigravity handoff")
struct AntigravityHandoffTests {
    @Test("The agy target uses -i with the prompt and lists images in it")
    func targetVector() throws {
        let arguments = try #require(
            AgentHandoffLaunch.arguments(
                target: .antigravity, source: .claudeCode, title: "Fix \"quoted\" title",
                handoffPath: ".rafu/handoffs/x/HANDOFF.md",
                imagePaths: ["/p/image-01.png", "/p,q/image-02.png", "-odd.png"]))
        #expect(arguments.count == 3)
        #expect(arguments[0] == "agy")
        // Never a positional prompt: agy refuses one.
        #expect(arguments[1] == "-i")
        let prompt = arguments[2]
        #expect(prompt.hasPrefix("Read .rafu/handoffs/x/HANDOFF.md. It is a Claude Code session"))
        #expect(prompt.contains("\"Fix 'quoted' title\""))
        #expect(prompt.contains("\"/p/image-01.png\""))
        #expect(prompt.contains("\"/p,q/image-02.png\""))
        #expect(prompt.contains("\"-odd.png\""))
        #expect(!prompt.contains("\n"))
        #expect(
            AgentHandoffLaunch.shellLine(arguments)?.hasPrefix("agy -i 'Read .rafu/") == true)
    }

    @Test("A long prompt stays under the limit; an unusable path gives nil")
    func promptBounds() throws {
        let paths = (0..<20).map {
            "/some/long/path/" + String(repeating: "d", count: 300) + "/image-\($0).png"
        }
        let arguments = try #require(
            AgentHandoffLaunch.arguments(
                target: .antigravity, source: .codex,
                title: String(repeating: "title ", count: 500),
                handoffPath: ".rafu/handoffs/x/HANDOFF.md", imagePaths: paths))
        #expect(arguments[2].utf8.count <= AgentHandoffLaunch.maximumPromptBytes)
        #expect(arguments[2].contains("more in the same folder"))
        #expect(
            AgentHandoffLaunch.arguments(
                target: .antigravity, source: .codex, title: "T",
                handoffPath: String(repeating: "p", count: 5_000), imagePaths: []) == nil)
        #expect(
            AgentHandoffLaunch.arguments(
                target: .antigravity, source: .codex, title: "T", handoffPath: "a\nb",
                imagePaths: []) == nil)
    }

    @Test("Antigravity as a source: prompts, replies and tools in order, no thinking")
    func sourceConversation() throws {
        let url = try AgentHistoryFixtures.temporaryFile(AntigravityFixtures.transcript)
        defer { try? FileManager.default.removeItem(at: url.deletingLastPathComponent()) }
        let conversation = try AgentHandoffLoader.load(fileURL: url, provider: .antigravity)
        #expect(conversation.provider == .antigravity)
        #expect(conversation.skippedLineCount == 1)
        #expect(
            conversation.items.map(\.kind) == [
                .message, .toolCall, .toolCall, .toolResult, .toolResult, .message,
            ])
        #expect(conversation.items.allSatisfy { $0.images.isEmpty })
        let prompt = conversation.items[0]
        #expect(prompt.text == "Please read @Sources/App.swift and fix it")
        #expect(prompt.attachmentPaths == ["Sources/App.swift"])
        #expect(conversation.items[1].attachmentPaths == ["/work/alpha/Sources/App.swift"])
        #expect(conversation.items[4].isError)
        #expect(conversation.turns.count == 1)

        // The handoff and the Agent Session tab agree on every item.
        let transcript = try AgentTranscriptLoader.load(
            fileURL: url, key: AgentHistorySessionKey(provider: .antigravity, sessionID: "a1"),
            limits: .standard)
        let visible = transcript.items.filter { $0.kind != .thinking }
        #expect(visible.map(\.text) == conversation.items.map(\.text))
        #expect(visible.map(\.toolName) == conversation.items.map(\.toolName))
    }

    @Test("Antigravity lines carry no images")
    func noImages() {
        let entry: [String: Any] = ["type": "USER_INPUT", "content": "x"]
        #expect(AgentHandoffLoader.images(in: entry, provider: .antigravity).isEmpty)
    }
}
