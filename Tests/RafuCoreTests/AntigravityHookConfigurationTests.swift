import Foundation
import RafuCore
import Testing

private let agyPaths = AgentTrackingPaths(
    root: URL(fileURLWithPath: "/Users/me/Library/Application Support/Rafu Lightning/AgentTracking")
)
private let agyDestination = URL(fileURLWithPath: "/Users/me/.gemini/config/hooks.json")

private func agyPlan(
    existing: Data?, removing: Bool = false, scope: AgentHookScope = .activity,
    identity: RafuAppIdentity = .lightning, spool: URL = agyPaths.spool
) throws -> AgentHookChange {
    try AgentHookConfiguration.plan(
        provider: .agy, destination: agyDestination, existing: existing,
        helper: agyPaths.helper, spool: spool, removing: removing, scope: scope,
        identity: identity)
}

private func document(_ data: Data) throws -> [String: Any] {
    try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
}

@Suite("Antigravity hook configuration")
struct AntigravityHookConfigurationTests {
    @Test("The hooks file is ~/.gemini/config/hooks.json")
    func destination() {
        let home = URL(fileURLWithPath: "/Users/me", isDirectory: true)
        #expect(
            AgentHookConfiguration.destination(provider: .agy, home: home, environment: [:]).path
                == "/Users/me/.gemini/config/hooks.json")
    }

    @Test("Activity Connect into no file writes four flat handlers under Rafu's hook name")
    func connectIntoNoFile() throws {
        let change = try agyPlan(existing: nil)
        #expect(change.changedEvents == AgentHookProvider.agy.hookEventNames)
        let file = try document(change.after)
        #expect(file.keys.sorted() == ["rafu-lightning-activity"])
        let named = try #require(file["rafu-lightning-activity"] as? [String: Any])
        for event in AgentHookProvider.agy.hookEventNames {
            let handlers = try #require(named[event] as? [[String: Any]])
            #expect(handlers.count == 1)
            #expect(handlers[0]["command"] as? String == change.command)
            #expect(handlers[0]["type"] as? String == "command")
            #expect(handlers[0]["timeout"] as? Int == 1)
            #expect(handlers[0]["matcher"] == nil)
        }
        #expect(change.command.hasSuffix(" agy '\(agyPaths.spool.path)'"))
        #expect(change.preview.contains("rafu-lightning-activity"))
        #expect(
            AgentHookConfiguration.isConnected(
                provider: .agy, existing: change.after, helper: agyPaths.helper,
                identity: .lightning))
        // The release app's hook name is another one.
        #expect(
            !AgentHookConfiguration.isConnected(
                provider: .agy, existing: change.after, helper: agyPaths.helper,
                identity: .release))
        #expect(
            AgentHookConfiguration.referencesHelper(
                provider: .agy, existing: change.after, helper: agyPaths.helper))
    }

    @Test("The release app uses rafu-activity and rafu-answers")
    func releaseNames() throws {
        let activity = try agyPlan(existing: Data("  \n".utf8), identity: .release)
        #expect(try document(activity.after).keys.sorted() == ["rafu-activity"])
        let answers = try agyPlan(existing: activity.after, scope: .answers, identity: .release)
        #expect(try document(answers.after).keys.sorted() == ["rafu-activity", "rafu-answers"])
    }

    @Test("Other named hooks are kept; a second Connect is a no-op")
    func keepsOthersAndIsIdempotent() throws {
        let existing = Data(
            """
            {"my-hooks": {"enabled": true, "Stop": [{"type": "command", "command": "say done"}],
              "PreToolUse": [{"matcher": "run_command", "hooks": [{"type": "command", "command": "audit"}]}]}}
            """.utf8)
        let first = try agyPlan(existing: existing)
        let file = try document(first.after)
        let mine = try #require(file["my-hooks"] as? [String: Any])
        #expect(mine["enabled"] as? Bool == true)
        #expect((mine["Stop"] as? [[String: Any]])?.first?["command"] as? String == "say done")
        #expect((mine["PreToolUse"] as? [[String: Any]])?.count == 1)
        let second = try agyPlan(existing: first.after)
        #expect(second.isNoOp)
        #expect(second.after == first.after)
    }

    @Test("Answers Connect writes the grouped PreToolUse form")
    func answersGrouped() throws {
        let activity = try agyPlan(existing: nil)
        let answers = try agyPlan(existing: activity.after, scope: .answers)
        #expect(answers.changedEvents == ["PreToolUse"])
        let named = try #require(
            try document(answers.after)["rafu-lightning-answers"] as? [String: Any])
        let groups = try #require(named["PreToolUse"] as? [[String: Any]])
        #expect(groups.count == 1)
        #expect(groups[0]["matcher"] as? String == "*")
        let handler = try #require((groups[0]["hooks"] as? [[String: Any]])?.first)
        #expect(handler["command"] as? String == answers.command)
        #expect(answers.command.hasSuffix(" --answer"))
        #expect(handler["timeout"] as? Int == 1)
        #expect(
            AgentHookConfiguration.isAnswerConnected(
                provider: .agy, existing: answers.after, helper: agyPaths.helper,
                identity: .lightning))
        // The answer entry alone does not make the activity hooks connected.
        #expect(
            !AgentHookConfiguration.isConnected(
                provider: .agy, existing: try agyPlan(existing: nil, scope: .answers).after,
                helper: agyPaths.helper, identity: .lightning))
    }

    @Test("A stale spool path is replaced, not duplicated")
    func staleSpool() throws {
        let old = try agyPlan(
            existing: nil, spool: URL(fileURLWithPath: "/old/AgentTracking/spool"))
        let fresh = try agyPlan(existing: old.after)
        #expect(!fresh.isNoOp)
        let named = try #require(
            try document(fresh.after)["rafu-lightning-activity"] as? [String: Any])
        let stop = try #require(named["Stop"] as? [[String: Any]])
        #expect(stop.count == 1)
        #expect(stop[0]["command"] as? String == fresh.command)
    }

    @Test("Disconnect removes only Rafu handlers; activity Disconnect also removes answers")
    func disconnect() throws {
        let activity = try agyPlan(existing: nil)
        let answers = try agyPlan(existing: activity.after, scope: .answers)
        // A person adds a handler under Rafu's own hook name.
        var file = try document(answers.after)
        var named = try #require(file["rafu-lightning-activity"] as? [String: Any])
        var stop = try #require(named["Stop"] as? [[String: Any]])
        stop.append(["type": "command", "command": "say finished"])
        named["Stop"] = stop
        file["rafu-lightning-activity"] = named
        file["other"] = ["SessionStart": [["type": "command", "command": "x"]]]
        let edited = try JSONSerialization.data(withJSONObject: file)
        let removal = try agyPlan(existing: edited, removing: true)
        #expect(
            Set(removal.changedEvents)
                == Set(AgentHookProvider.agy.hookEventNames + ["PreToolUse"]))
        #expect(removal.preview.contains("--answer"))
        let after = try document(removal.after)
        #expect(after["rafu-lightning-answers"] == nil)
        let left = try #require(after["rafu-lightning-activity"] as? [String: Any])
        #expect(left.keys.sorted() == ["Stop"])
        #expect(
            (left["Stop"] as? [[String: Any]])?.first?["command"] as? String == "say finished")
        #expect(after["other"] != nil)
        #expect(
            !AgentHookConfiguration.referencesHelper(
                provider: .agy, existing: removal.after, helper: agyPaths.helper))
        // The answers Disconnect removes only the answer hook.
        let answersOnly = try agyPlan(existing: answers.after, removing: true, scope: .answers)
        #expect(try document(answersOnly.after).keys.sorted() == ["rafu-lightning-activity"])
    }

    @Test("Bad shapes are refused")
    func badShapes() {
        #expect(throws: AgentHookConfigurationError.unexpectedStructure) {
            try agyPlan(existing: Data(#"{"rafu-lightning-activity": []}"#.utf8))
        }
        #expect(throws: AgentHookConfigurationError.unexpectedStructure) {
            try agyPlan(existing: Data(#"{"rafu-lightning-activity": {"Stop": {}}}"#.utf8))
        }
        #expect(throws: AgentHookConfigurationError.unparseableConfiguration) {
            try agyPlan(existing: Data("[1, 2]".utf8))
        }
        #expect(throws: AgentHookConfigurationError.configurationTooLarge) {
            try agyPlan(
                existing: Data(
                    repeating: 0x20, count: AgentHookConfiguration.maximumConfigurationBytes + 1))
        }
    }
}
