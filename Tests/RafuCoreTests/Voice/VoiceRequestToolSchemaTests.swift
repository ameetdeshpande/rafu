import Foundation
import Testing

@testable import RafuCore

@Suite("Voice request tools: area and card lines")
struct VoiceRequestToolSchemaTests {
    private static func command(
        _ command: String, cwd: String? = nil, reason: String? = nil,
        permissions: [String] = [], terminalOnly: Bool = false
    ) -> CanvasAgentRequest {
        CanvasAgentRequest(
            kind: .command, command: command, cwd: cwd, reason: reason, permissions: permissions,
            terminalOnly: terminalOnly)
    }

    // MARK: Area

    @Test("The area has two sound tools with the planned risks")
    func area() {
        let area = VoiceRequestTools.area
        #expect(area.tools.map(\.name) == ["agent_requests", "agent_request_answer"])
        #expect(area.risks["agent_requests"] == .read)
        #expect(area.risks["agent_request_answer"] == .sensitive)
        #expect(
            VoiceAppToolAreas.problems(
                in: [area], reserved: VoiceAppToolAreas.reservedNames
            ).isEmpty)
        #expect(area.personaRules?.contains("never guess") == true)
        #expect(area.personaRules?.contains("which one") == true)
        #expect(area.personaRules?.contains("session or always") == true)
    }

    @Test("The answer tool takes only allow or deny, and a terminal text")
    func answerSchema() throws {
        let tool = try #require(VoiceRequestTools.area.tools.last)
        #expect(tool.parameters["additionalProperties"] == false)
        #expect(tool.parameters["required"] == ["answer"])
        #expect(tool.parameters["properties"]?["answer"]?["enum"] == ["allow", "deny"])
        #expect(tool.parameters["properties"]?["terminal"] != nil)
        let list = try #require(VoiceRequestTools.area.tools.first)
        #expect(list.parameters["properties"] == .object([:]))
    }

    // MARK: Card lines

    @Test("A short command shows its line, the folder and each permission line")
    func shortCommand() {
        let request = Self.command(
            "swift build", cwd: "/work/rafu", permissions: ["Network: https example.com"])
        #expect(
            VoiceRequestCard.lines(for: request) == [
                "swift build", "In /work/rafu", "Network: https example.com",
            ])
    }

    @Test("A command with two lines gives two lines")
    func twoLines() {
        #expect(VoiceRequestCard.lines(for: Self.command("cd a\nls")) == ["cd a", "ls"])
    }

    @Test("A blank line in a command stays a line")
    func blankLine() {
        #expect(VoiceRequestCard.lines(for: Self.command("a\n\nb")) == ["a", "", "b"])
    }

    @Test("Seven lines fit; eight lines do not")
    func lineCount() {
        let seven = (1...7).map { "l\($0)" }.joined(separator: "\n")
        let eight = (1...8).map { "l\($0)" }.joined(separator: "\n")
        #expect(VoiceRequestCard.lines(for: Self.command(seven))?.count == 7)
        #expect(VoiceRequestCard.lines(for: Self.command(eight)) == nil)
        // The folder is a line too.
        #expect(VoiceRequestCard.lines(for: Self.command(seven, cwd: "/w")) == nil)
    }

    @Test("A line of 240 characters fits; 241 does not")
    func lineLength() {
        let fits = String(repeating: "a", count: 240)
        #expect(VoiceRequestCard.lines(for: Self.command(fits)) == [fits])
        #expect(VoiceRequestCard.lines(for: Self.command(fits + "a")) == nil)
    }

    @Test("A request that would wrap past the card is not answered by voice")
    func wrappedBudget() {
        // Seven lines of 240 characters are 7 x 6 wrapped lines.
        let line = String(repeating: "a", count: 240)
        let long = Array(repeating: line, count: 7).joined(separator: "\n")
        #expect(VoiceRequestCard.lines(for: Self.command(long)) == nil)
    }

    @Test("A terminal-only request has no lines")
    func terminalOnly() {
        #expect(VoiceRequestCard.lines(for: Self.command("ls", terminalOnly: true)) == nil)
    }

    @Test("A question, a plan, a notice and a file change are never answered by voice")
    func refusedKinds() {
        let question = CanvasAgentRequest.Question(
            id: "q", header: "H", text: "Which?",
            choices: [
                .init(label: "A", detail: ""), .init(label: "B", detail: ""),
            ])
        let change = CanvasAgentRequest.FileChange(
            path: "a.txt", kind: .create, body: "hi", isDiff: false, movePath: nil)
        let requests = [
            CanvasAgentRequest(kind: .userInput, questions: [question]),
            CanvasAgentRequest(kind: .plan, text: "plan"),
            CanvasAgentRequest(kind: .notice, reason: "notice", text: "text"),
            CanvasAgentRequest(kind: .fileChange, cwd: "/w", fileChanges: [change]),
        ]
        for request in requests {
            #expect(
                VoiceRequestCard.lines(for: request) == nil, Comment(rawValue: "\(request.kind)"))
        }
    }

    @Test("A control character in a line refuses the request")
    func controlCharacter() {
        // A control character would change under the card's own cleaning.
        // (The request itself already refuses most of them, so this also holds
        // when the request kept one.)
        #expect(VoiceRequestCard.lines(for: Self.command("a\tb")) == nil)
        #expect(VoiceRequestCard.lines(for: Self.command("a\u{07}b")) == nil)
    }

    @Test("A tool call shows the raw tool identity, then the arguments")
    func toolCall() {
        let request = CanvasAgentRequest(
            kind: .toolCall, command: #"{"path":"a"}"#,
            reason: "Files: Read\nmcp__files__read")
        #expect(
            VoiceRequestCard.lines(for: request) == [
                "Files: Read", "mcp__files__read", #"{"path":"a"}"#,
            ])
        // No identity, or no arguments: nothing a person could read whole.
        #expect(
            VoiceRequestCard.lines(for: CanvasAgentRequest(kind: .toolCall, command: "{}")) == nil)
    }

    @Test("A permissions request shows its folder, reason and lines; one with none has no lines")
    func permissions() {
        let request = CanvasAgentRequest(
            kind: .permissions, cwd: "/w", reason: "Needs network", permissions: ["Network: on"])
        #expect(
            VoiceRequestCard.lines(for: request) == ["In /w", "Needs network", "Network: on"])
        #expect(VoiceRequestCard.lines(for: CanvasAgentRequest(kind: .permissions)) == nil)
    }

    @Test("A terminal title is one line of at most 80 characters")
    func title() {
        let shown = VoiceRequestCard.displayTitle("a\nb" + String(repeating: "c", count: 200))
        #expect(!shown.contains("\n"))
        #expect(shown.count <= VoiceRequestTools.titleLimit + 1)
    }
}
