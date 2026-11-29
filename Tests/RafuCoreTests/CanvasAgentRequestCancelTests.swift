import Foundation
import Testing

@testable import RafuCore

@Suite("Canvas agent request: no cancel answer")
struct CanvasAgentRequestCancelTests {
    private static let reason = "Antigravity tool: run_command\nrun_command"

    @Test("A request with no cancel answer offers no cancel and refuses one")
    func noCancel() {
        let command = CanvasAgentRequest(
            kind: .command, command: "date > b.txt", offersSessionAllow: false,
            offersCancel: false)
        #expect(command.options.map(\.decision) == [.accept, .decline])
        #expect(!command.permits(.cancel))
        #expect(command.permits(.accept))
        #expect(command.permits(.decline))
        let tool = CanvasAgentRequest(
            kind: .toolCall, command: "{}", reason: Self.reason, offersSessionAllow: false,
            offersCancel: false)
        #expect(tool.options.map(\.label) == ["Allow", "Deny"])
        #expect(!tool.permits(.cancel))
    }

    @Test("The default keeps cancel, and a lasting remember choice stays hidden")
    func defaultKeepsCancel() {
        let request = CanvasAgentRequest(
            kind: .command, command: "ls",
            persistChoices: [
                .init(kind: .session, line: "Yes, and always allow in this conversation")
            ],
            offersSessionAllow: false, offersCancel: false)
        #expect(request.options.map(\.decision) == [.accept, .decline])
        #expect(CanvasAgentRequest(kind: .command, command: "ls").permits(.cancel))
    }

    @Test("An older peer's JSON decodes with cancel offered; a new one round-trips false")
    func decoding() throws {
        let request = CanvasAgentRequest(
            kind: .command, command: "ls", offersSessionAllow: false, offersCancel: false)
        let data = try JSONEncoder().encode(request)
        let back = try JSONDecoder().decode(CanvasAgentRequest.self, from: data)
        #expect(back.offersCancel == false)
        #expect(back == request)
        var object = try #require(
            try JSONSerialization.jsonObject(with: data) as? [String: Any])
        object.removeValue(forKey: "offersCancel")
        let old = try JSONDecoder().decode(
            CanvasAgentRequest.self, from: JSONSerialization.data(withJSONObject: object))
        #expect(old.offersCancel)
        #expect(old.permits(.cancel))
    }
}
