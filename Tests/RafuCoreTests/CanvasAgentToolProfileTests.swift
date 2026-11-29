import Foundation
import Testing

@testable import RafuCore

@Suite("terminal_create profile argument")
struct CanvasAgentToolProfileTests {
    @Test("profile is accepted with agent claude or codex, and shows in the approval")
    func accepted() throws {
        for agent in ["claude", "codex"] {
            let call = try CanvasAgentToolCall.parse(
                tool: "terminal_create", arguments: ["agent": agent, "profile": " Personal "])
            #expect(call.profile == "Personal")
            #expect(call.approvalSummary.contains("Profile: Personal"))
        }
    }

    @Test(
        "profile is refused with another agent, with a command, alone, too long or with a control")
    func refused() {
        #expect(
            throws: CanvasAgentToolError.invalidArgumentReason(
                key: "profile", reason: CanvasAgentToolCall.profileAgentReason)
        ) {
            try CanvasAgentToolCall.parse(
                tool: "terminal_create", arguments: ["agent": "gemini", "profile": "Personal"])
        }
        #expect(
            throws: CanvasAgentToolError.invalidArgumentReason(
                key: "profile", reason: CanvasAgentToolCall.profileCommandReason)
        ) {
            try CanvasAgentToolCall.parse(
                tool: "terminal_create", arguments: ["command": ["ls"], "profile": "Personal"])
        }
        #expect(throws: CanvasAgentToolError.self) {
            try CanvasAgentToolCall.parse(
                tool: "terminal_create", arguments: ["profile": "Personal"])
        }
        #expect(throws: CanvasAgentToolError.invalidArgument("profile")) {
            try CanvasAgentToolCall.parse(
                tool: "terminal_create",
                arguments: ["agent": "claude", "profile": String(repeating: "a", count: 41)])
        }
        #expect(throws: CanvasAgentToolError.invalidArgument("profile")) {
            try CanvasAgentToolCall.parse(
                tool: "terminal_create", arguments: ["agent": "claude", "profile": "a\u{7}b"])
        }
    }

    @Test("The schema and the tool text name the account profile rule")
    func schemaAndText() throws {
        let entry = try #require(
            CanvasAgentToolCatalog.definitions.first {
                $0["name"] as? String == "terminal_create"
            })
        let schema = try #require(entry["inputSchema"] as? [String: Any])
        let properties = try #require(schema["properties"] as? [String: Any])
        #expect(properties["profile"] != nil)
        let description = try #require(entry["description"] as? String)
        #expect(description.contains("A different profile always asks the user."))
    }

    @Test("App question lines replace the plain Profile line")
    func questionLines() {
        var call = CanvasAgentToolCall(tool: .terminalCreate)
        call.agent = "claude"
        call.profile = "Personal"
        call.profileLines = ["Claude wants to start Claude Code with the profile Personal."]
        #expect(call.approvalSummary.contains(call.profileLines![0]))
        #expect(!call.approvalSummary.contains("Profile: Personal"))
    }
}
