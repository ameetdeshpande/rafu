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
            // Only `Stop` runs the message note mode.
            let expected =
                event == "Stop" ? change.command + " --message-note" : change.command
            #expect(handlers[0]["command"] as? String == expected)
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
        #expect(stop[0]["command"] as? String == fresh.command + " --message-note")
    }

    /// The file an older Rafu wrote: the plain command on all four events.
    private func olderRafuFile() throws -> Data {
        let command = AgentHookConfiguration.command(
            helper: agyPaths.helper, provider: .agy, spool: agyPaths.spool)
        var named: [String: Any] = [:]
        for event in AgentHookProvider.agy.hookEventNames {
            named[event] = [["type": "command", "command": command, "timeout": 1]]
        }
        return try JSONSerialization.data(withJSONObject: ["rafu-lightning-activity": named])
    }

    @Test("Only the Stop entry has the message note flag; the state is connected")
    func stopHasTheFlag() throws {
        let change = try agyPlan(existing: nil)
        let named = try #require(
            try document(change.after)["rafu-lightning-activity"] as? [String: Any])
        for event in AgentHookProvider.agy.hookEventNames {
            let command = try #require(
                (named[event] as? [[String: Any]])?.first?["command"] as? String)
            #expect(command.hasSuffix(" --message-note") == (event == "Stop"))
            #expect(
                command
                    == AgentHookConfiguration.activityCommand(
                        helper: agyPaths.helper, provider: .agy, spool: agyPaths.spool,
                        event: event))
        }
        #expect(
            AgentHookConfiguration.activityState(
                provider: .agy, existing: change.after, helper: agyPaths.helper,
                identity: .lightning) == .connected)
        // The flag is not the answer flag: the activity hooks stay connected
        // and the answer hook does not.
        #expect(
            !AgentHookConfiguration.isAnswerConnected(
                provider: .agy, existing: change.after, helper: agyPaths.helper,
                identity: .lightning))
    }

    @Test("An entry of an older Rafu is outdated; Connect replaces only Stop")
    func olderEntryIsOutdated() throws {
        let old = try olderRafuFile()
        #expect(
            AgentHookConfiguration.isConnected(
                provider: .agy, existing: old, helper: agyPaths.helper, identity: .lightning))
        #expect(
            AgentHookConfiguration.activityState(
                provider: .agy, existing: old, helper: agyPaths.helper, identity: .lightning)
                == .outdated)
        let update = try agyPlan(existing: old)
        #expect(update.changedEvents == ["Stop"])
        #expect(update.preview.contains("--message-note"))
        let named = try #require(
            try document(update.after)["rafu-lightning-activity"] as? [String: Any])
        let stop = try #require(named["Stop"] as? [[String: Any]])
        #expect(stop.count == 1)
        #expect((stop[0]["command"] as? String)?.hasSuffix(" --message-note") == true)
        #expect(
            AgentHookConfiguration.activityState(
                provider: .agy, existing: update.after, helper: agyPaths.helper,
                identity: .lightning) == .connected)
        #expect(try agyPlan(existing: update.after).isNoOp)
    }

    @Test("Disconnect removes both the old and the new Stop form")
    func disconnectRemovesBothForms() throws {
        let old = try olderRafuFile()
        var file = try document(try agyPlan(existing: nil).after)
        var named = try #require(file["rafu-lightning-activity"] as? [String: Any])
        let oldNamed = try #require(try document(old)["rafu-lightning-activity"] as? [String: Any])
        var stop = try #require(named["Stop"] as? [Any])
        stop += try #require(oldNamed["Stop"] as? [Any])
        named["Stop"] = stop
        file["rafu-lightning-activity"] = named
        let both = try JSONSerialization.data(withJSONObject: file)
        let removal = try agyPlan(existing: both, removing: true)
        #expect(try document(removal.after)["rafu-lightning-activity"] == nil)
        #expect(
            AgentHookConfiguration.activityState(
                provider: .agy, existing: removal.after, helper: agyPaths.helper,
                identity: .lightning) == .notConnected)
    }

    @Test("Other providers are never outdated")
    func otherProvidersNeverOutdated() throws {
        let claude = try AgentHookConfiguration.plan(
            provider: .claude, destination: URL(fileURLWithPath: "/tmp/settings.json"),
            existing: nil, helper: agyPaths.helper, spool: agyPaths.spool, removing: false)
        #expect(
            AgentHookConfiguration.activityState(
                provider: .claude, existing: claude.after, helper: agyPaths.helper) == .connected)
        #expect(!claude.after.isEmpty)
        #expect(!String(decoding: claude.after, as: UTF8.self).contains("--message-note"))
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
