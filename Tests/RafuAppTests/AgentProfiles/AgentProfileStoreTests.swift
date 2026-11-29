import Foundation
import RafuCore
import Testing

@testable import RafuApp

private let home = "/Users/tester"

@MainActor
private func withSuite<T>(_ body: (UserDefaults) throws -> T) rethrows -> T {
    let name = "rafu-agent-profiles-\(UUID().uuidString)"
    let defaults = UserDefaults(suiteName: name)!
    defer { defaults.removePersistentDomain(forName: name) }
    return try body(defaults)
}

@MainActor
private func addProfile(
    _ store: AgentProfileStore, _ kind: AgentProfileKind = .claude, name: String,
    folder: String? = nil, roots: [String] = []
) -> Result<AgentProfile, AgentProfileValidation.Problem> {
    store.add(
        kind: kind, name: name,
        folder: folder
            ?? "~/.\(kind.rawValue)-\(name.trimmingCharacters(in: .whitespaces).lowercased())",
        home: home, workspaceRoots: roots, isDirectory: { _ in true })
}

@MainActor
@Suite("Agent profile store")
struct AgentProfileStoreTests {
    @Test("Add, rename and remove change the list and persist it")
    func lifecycle() throws {
        try withSuite { defaults in
            let store = AgentProfileStore(defaults: defaults)
            #expect(store.profiles.isEmpty)
            let added = try addProfile(store, name: " Work ").get()
            #expect(added.name == "Work")
            #expect(added.configDirectory == "/Users/tester/.claude-work")
            #expect(store.profiles == [added])

            let renamed = try store.rename(added.id, to: "Office").get()
            #expect(renamed.name == "Office")
            #expect(store.profile(id: added.id)?.name == "Office")
            #expect(AgentProfileStore(defaults: defaults).profiles == [renamed])

            let removed = try store.remove(added.id).get()
            #expect(removed.id == added.id)
            #expect(store.profiles.isEmpty)
            #expect(AgentProfileStore(defaults: defaults).profiles.isEmpty)
        }
    }

    @Test("A refused change leaves the list and the stored bytes alone")
    func refusals() throws {
        try withSuite { defaults in
            let store = AgentProfileStore(defaults: defaults)
            _ = try addProfile(store, name: "Work").get()
            let stored = defaults.data(forKey: AgentProfileStore.key)
            #expect(
                addProfile(store, name: "work", folder: "~/.claude-other") == .failure(.nameInUse))
            #expect(
                addProfile(store, name: "Other", folder: "~/.claude-work") == .failure(.folderInUse)
            )
            #expect(
                addProfile(store, name: "Other", folder: "~/.claude")
                    == .failure(.folderIsDefaultAccount))
            #expect(
                addProfile(store, name: "Other", folder: "/repo/x", roots: ["/repo"])
                    == .failure(.folderInWorkspace))
            #expect(store.rename(UUID(), to: "X") == .failure(.profileNotFound))
            #expect(store.remove(UUID()) == .failure(.profileNotFound))
            let missing = store.add(
                kind: .claude, name: "Gone", folder: "~/.claude-gone", home: home,
                isDirectory: { _ in false })
            #expect(missing == .failure(.folderNotFound))
            #expect(store.profiles.count == 1)
            #expect(defaults.data(forKey: AgentProfileStore.key) == stored)
        }
    }

    @Test("The same name may be used by a profile of the other kind")
    func nameAcrossKinds() throws {
        try withSuite { defaults in
            let store = AgentProfileStore(defaults: defaults)
            _ = try addProfile(store, .claude, name: "Work").get()
            _ = try addProfile(store, .codex, name: "Work").get()
            #expect(store.profiles(of: .claude).count == 1)
            #expect(store.profiles(of: .codex).count == 1)
        }
    }

    @Test("The list holds at most 16 profiles")
    func limit() throws {
        try withSuite { defaults in
            let store = AgentProfileStore(defaults: defaults)
            for index in 0..<AgentProfileStore.limit {
                _ = try addProfile(store, name: "P\(index)").get()
            }
            #expect(store.profiles.count == 16)
            #expect(addProfile(store, name: "Extra") == .failure(.limitReached))
            #expect(store.profiles.count == 16)
            let first = try #require(store.profiles.first)
            _ = try store.remove(first.id).get()
            _ = try addProfile(store, name: "Extra").get()
            #expect(store.profiles.count == 16)
        }
    }

    @Test("Bytes that do not decode give an empty list and stay until the next change")
    func undecodable() throws {
        try withSuite { defaults in
            let junk = Data("not json".utf8)
            defaults.set(junk, forKey: AgentProfileStore.key)
            let store = AgentProfileStore(defaults: defaults)
            #expect(store.profiles.isEmpty)
            #expect(defaults.data(forKey: AgentProfileStore.key) == junk)
            _ = try addProfile(store, name: "Work").get()
            #expect(AgentProfileStore(defaults: defaults).profiles.count == 1)
        }
    }

    @Test("A stored profile list round-trips with every field")
    func roundTrip() throws {
        try withSuite { defaults in
            let store = AgentProfileStore(defaults: defaults)
            let added = try store.add(
                kind: .codex, name: "Team", folder: "~/.codex-team", home: home,
                cleansProviderVariables: false, expectedSignIn: .chatGPT, createdByRafu: true,
                isDirectory: { _ in true }
            ).get()
            let reloaded = AgentProfileStore(defaults: defaults).profiles
            #expect(reloaded == [added])
            #expect(reloaded.first?.expectedSignIn == .chatGPT)
            #expect(reloaded.first?.createdByRafu == true)
            #expect(reloaded.first?.cleansProviderVariables == false)
        }
    }

    @Test("Each kind maps to its roster entry")
    func rosterMapping() {
        #expect(AgentProfileKind.claude.cli == .claudeCode)
        #expect(AgentProfileKind.codex.cli == .codex)
    }
}

@Suite("Agent profile email preference")
struct AgentProfileEmailPreferenceTests {
    @Test("Off by default, read from user defaults, and a test switch wins")
    func preference() {
        let name = "rafu-agent-email-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: name)!
        defer { defaults.removePersistentDomain(forName: name) }
        #expect(!AgentProfileEmailPreference.isOn(defaults))
        defaults.set(true, forKey: AgentProfileEmailPreference.key)
        #expect(AgentProfileEmailPreference.isOn(defaults))
        #expect(AgentProfileEmailPreference.key == "agents.profiles.showEmail")
        let off = AgentProfileEmailPreference.TestSwitch(false)
        AgentProfileEmailPreference.$override.withValue(off) {
            #expect(!AgentProfileEmailPreference.isOn(defaults))
            off.isOn = true
            #expect(AgentProfileEmailPreference.isOn(defaults))
        }
    }
}
