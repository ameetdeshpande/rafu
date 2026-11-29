import Foundation
import Testing

@testable import RafuCore

@Suite("Voice Meetings tools")
struct VoiceMeetingToolSchemaTests {
    private static let names = ["meetings_open", "meetings_status", "meeting_record"]

    @Test("The area has the three tools, in order, each with a risk")
    func threeTools() {
        let area = VoiceMeetingTools.area
        #expect(area.id == "meetings")
        #expect(area.tools.map(\.name) == Self.names)
        #expect(area.risks["meetings_open"] == .read)
        #expect(area.risks["meetings_status"] == .read)
        #expect(area.risks["meeting_record"] == .sensitive)
        #expect(area.personaRules?.isEmpty == false)
    }

    @Test("Each tool takes a closed object; meeting_record needs one of four actions")
    func closedObjects() throws {
        for tool in VoiceMeetingTools.area.tools {
            #expect(tool.parameters["type"] == "object", Comment(rawValue: tool.name))
            #expect(tool.parameters["additionalProperties"] == false, Comment(rawValue: tool.name))
        }
        let record = try #require(
            VoiceMeetingTools.area.tools.first { $0.name == "meeting_record" })
        #expect(record.parameters["required"] == .array([.string("action")]))
        guard case .object(let properties)? = record.parameters["properties"],
            case .object(let action)? = properties["action"]
        else {
            Issue.record("meeting_record has no action property")
            return
        }
        #expect(properties.keys.sorted() == ["action"])
        #expect(
            action["enum"] == .array(["start", "stop", "pause", "resume"].map { .string($0) }))
        for name in ["meetings_open", "meetings_status"] {
            let tool = VoiceMeetingTools.area.tools.first { $0.name == name }
            #expect(tool?.parameters["required"] == .array([]), Comment(rawValue: name))
        }
    }

    @Test("The real areas have no problem and no Meetings name is reserved")
    func areaIsSound() {
        let reserved = VoiceAppToolAreas.reservedNames
        #expect(VoiceAppToolAreas.problems(in: VoiceAppToolAreas.all, reserved: reserved).isEmpty)
        for name in Self.names { #expect(!reserved.contains(name), Comment(rawValue: name)) }
        // The hidden board tools stay hidden: no area tool takes their names.
        for hidden in ["meeting_access", "meeting_search", "meeting_read"] {
            #expect(reserved.contains(hidden), Comment(rawValue: hidden))
            #expect(!VoiceMeetingTools.area.declares(hidden), Comment(rawValue: hidden))
        }
    }

    @Test("The tools are in the Rafu scope and not in the Ensemble scope")
    func scopes() {
        let rafu = VoiceToolSchema.tools(for: .rafu).map(\.name)
        let ensemble = VoiceToolSchema.tools(for: .ensemble(boardID: "board")).map(\.name)
        for name in Self.names {
            #expect(rafu.contains(name), Comment(rawValue: name))
            #expect(!ensemble.contains(name), Comment(rawValue: name))
        }
        #expect(VoiceToolSchema.extraRisk(of: "meeting_record") == .sensitive)
        #expect(VoiceToolSchema.extraRisk(of: "meetings_status") == .read)
    }

    @Test("The backend instructions carry the Meetings rules, and only without empty areas")
    func personaRules() {
        let rules = VoiceMeetingTools.area.personaRules ?? ""
        #expect(rules.contains("Confirm card"))
        #expect(rules.contains("voice_confirm"))
        #expect(rules.contains("cannot read or name a meeting"))
        let withRules = VoicePersona.rafu.backendInstructions()
        let without = VoicePersona.rafu.backendInstructions(areas: [])
        #expect(withRules.contains(rules))
        #expect(!without.contains(rules))
    }

    @Test("The state words are fixed and cover each recorder state")
    func stateWords() {
        let meeting = MeetingID()
        #expect(VoiceMeetingTools.stateWord(.idle) == "not_recording")
        #expect(VoiceMeetingTools.stateWord(.starting) == "starting")
        #expect(VoiceMeetingTools.stateWord(.recording(meeting)) == "recording")
        #expect(VoiceMeetingTools.stateWord(.paused(meeting)) == "paused")
        #expect(VoiceMeetingTools.stateWord(.stopping(meeting)) == "stopping")
        #expect(VoiceMeetingTools.stateWord(.problem(.noBuffers)) == "problem")
    }

    @Test("A reply has no key other than ok, state, error and message, and no meeting value")
    func replyKeys() throws {
        let meeting = MeetingID()
        let replies = [
            VoiceMeetingTools.stateReply(.recording(meeting)),
            VoiceMeetingTools.stateReply(nil),
            VoiceMeetingTools.okReply("The recording stops."),
            VoiceJSON.toolError("not_recording", VoiceMeetingTools.notRecordingMessage),
        ]
        for reply in replies {
            let object = try #require(
                try JSONSerialization.jsonObject(with: Data(reply.utf8)) as? [String: Any])
            #expect(Set(object.keys).isSubset(of: ["ok", "state", "error", "message"]))
            #expect(!reply.contains(meeting.rawValue.uuidString))
        }
    }
}
