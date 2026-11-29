import Foundation
import Testing

@testable import RafuCore

@Suite("Voice app tools area")
struct VoiceAppToolSchemaTests {
    private static func summary(
        _ provider: AgentHistoryProvider, id: String, folder: String?, updated: Date? = nil,
        started: Date? = nil, modified: Date = Date(timeIntervalSince1970: 0)
    ) -> AgentHistorySessionSummary {
        AgentHistorySessionSummary(
            key: AgentHistorySessionKey(provider: provider, sessionID: id), title: "Title \(id)",
            projectPath: folder, startedAt: started, updatedAt: updated, gitBranch: nil,
            messageCount: 1, isMessageCountEstimated: false,
            fileURL: URL(fileURLWithPath: "/tmp/\(id).jsonl"), fileSize: 1,
            modificationDate: modified)
    }

    private static func date(_ seconds: TimeInterval) -> Date {
        Date(timeIntervalSince1970: seconds)
    }

    // MARK: Area

    @Test("The area has the three tools, closed objects and the planned risks")
    func areaShape() throws {
        let area = VoiceAppTools.area
        #expect(area.id == "app")
        #expect(area.tools.map(\.name) == ["new_window", "now_playing", "agent_resume"])
        for tool in area.tools {
            #expect(tool.parameters["type"] == "object", Comment(rawValue: tool.name))
            #expect(tool.parameters["additionalProperties"] == false, Comment(rawValue: tool.name))
        }
        #expect(area.risks["new_window"] == .edit)
        #expect(area.risks["now_playing"] == .edit)
        #expect(area.risks["agent_resume"] == .sensitive)
        #expect(area.risks.count == 3)
        let rules = try #require(area.personaRules)
        for name in ["new_window", "now_playing", "agent_resume"] {
            #expect(rules.contains(name), Comment(rawValue: name))
        }
        #expect(rules.contains("cannot name or describe a session"))
    }

    @Test("The arguments are required enums")
    func arguments() {
        let tools = Dictionary(
            uniqueKeysWithValues: VoiceAppTools.area.tools.map { ($0.name, $0) })
        #expect(tools["new_window"]?.parameters["required"] == .array([]))
        #expect(tools["now_playing"]?.parameters["required"] == .array(["action"]))
        #expect(tools["agent_resume"]?.parameters["required"] == .array(["agent"]))
        #expect(
            tools["now_playing"]?.parameters["properties"]?["action"]?["enum"]
                == .array(["play_pause", "next", "previous"]))
        #expect(
            tools["agent_resume"]?.parameters["properties"]?["agent"]?["enum"]
                == .array(["claude", "codex", "agy"]))
    }

    @Test("The real areas have no problem, and the three names are free")
    func realAreasAreSound() {
        #expect(
            VoiceAppToolAreas.problems(
                in: VoiceAppToolAreas.all, reserved: VoiceAppToolAreas.reservedNames
            ).isEmpty)
        for name in ["new_window", "now_playing", "agent_resume"] {
            #expect(!VoiceAppToolAreas.reservedNames.contains(name), Comment(rawValue: name))
            #expect(VoiceAppToolAreas.risk(of: name) != nil, Comment(rawValue: name))
        }
    }

    @Test("A spoken agent maps to its history provider")
    func providers() {
        #expect(VoiceAppTools.provider(forAgent: "claude") == .claudeCode)
        #expect(VoiceAppTools.provider(forAgent: "codex") == .codex)
        #expect(VoiceAppTools.provider(forAgent: "agy") == .antigravity)
        #expect(VoiceAppTools.provider(forAgent: "gemini") == nil)
    }

    // MARK: Newest session

    @Test("The newest session of the agent, in the folder, wins")
    func newest() {
        let sessions = [
            Self.summary(.codex, id: "a", folder: "/work/app", updated: Self.date(100)),
            Self.summary(.codex, id: "b", folder: "/work/app/sub", updated: Self.date(300)),
            Self.summary(.codex, id: "c", folder: "/work/other", updated: Self.date(900)),
            Self.summary(.claudeCode, id: "d", folder: "/work/app", updated: Self.date(800)),
        ]
        let codex = VoiceAppTools.newestSession(
            in: sessions, provider: .codex, folders: ["/work/app"])
        #expect(codex?.key.sessionID == "b")
        let claude = VoiceAppTools.newestSession(
            in: sessions, provider: .claudeCode, folders: ["/work/app"])
        #expect(claude?.key.sessionID == "d")
        #expect(
            VoiceAppTools.newestSession(
                in: sessions, provider: .antigravity, folders: ["/work/app"])
                == nil)
    }

    @Test("A session outside the folder, or with no folder, is not taken")
    func outside() {
        let sessions = [
            Self.summary(.codex, id: "a", folder: "/work/app-other", updated: Self.date(500)),
            Self.summary(.codex, id: "b", folder: "/work", updated: Self.date(600)),
            Self.summary(.codex, id: "c", folder: nil, updated: Self.date(700)),
            Self.summary(.codex, id: "d", folder: "relative/app", updated: Self.date(800)),
        ]
        #expect(
            VoiceAppTools.newestSession(in: sessions, provider: .codex, folders: ["/work/app"])
                == nil)
        #expect(VoiceAppTools.newestSession(in: sessions, provider: .codex, folders: []) == nil)
    }

    @Test("Either folder form of the window matches")
    func folderForms() {
        let sessions = [Self.summary(.codex, id: "a", folder: "/private/work/app", updated: nil)]
        #expect(
            VoiceAppTools.newestSession(
                in: sessions, provider: .codex, folders: ["/work/app", "/private/work/app"])?
                .key.sessionID == "a")
    }

    @Test("A missing updated date falls back to the start date, then to the file date")
    func missingDates() {
        let sessions = [
            Self.summary(
                .codex, id: "started", folder: "/w", started: Self.date(200),
                modified: Self.date(1)),
            Self.summary(.codex, id: "file", folder: "/w", modified: Self.date(500)),
            Self.summary(
                .codex, id: "updated", folder: "/w", updated: Self.date(300), started: Self.date(1),
                modified: Self.date(1)),
        ]
        #expect(
            VoiceAppTools.newestSession(in: sessions, provider: .codex, folders: ["/w"])?
                .key.sessionID == "file")
        #expect(
            VoiceAppTools.newestSession(
                in: Array(sessions.prefix(1) + sessions.suffix(1)), provider: .codex,
                folders: ["/w"])?.key.sessionID == "updated")
    }

    @Test("With the same date the first session wins")
    func tie() {
        let sessions = [
            Self.summary(.codex, id: "first", folder: "/w", updated: Self.date(10)),
            Self.summary(.codex, id: "second", folder: "/w", updated: Self.date(10)),
        ]
        #expect(
            VoiceAppTools.newestSession(in: sessions, provider: .codex, folders: ["/w"])?
                .key.sessionID == "first")
    }
}
