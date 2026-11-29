import Foundation
import RafuCore
import Synchronization
import Testing

@testable import RafuApp

/// A temporary folder that stands in for the home folder. Removed at the end.
private func withTemporaryHome<T>(_ body: (String) async throws -> T) async rethrows -> T {
    let root = FileManager.default.temporaryDirectory
        .appendingPathComponent("rafu-profile-maker-\(UUID().uuidString)", isDirectory: true)
    try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: root) }
    return try await body(root.path)
}

private func listing(_ path: String) -> [String] {
    ((try? FileManager.default.subpathsOfDirectory(atPath: path)) ?? []).sorted()
}

@Suite("Agent profile folder maker")
struct AgentProfileFolderMakerTests {
    @Test("Make gives one empty folder with mode 0700")
    func makesEmptyFolder() async throws {
        try await withTemporaryHome { home in
            let path = home + "/.claude-personal"
            try await AgentProfileFolderMaker().make(at: path)
            #expect(AgentProfileStore.folderExists(path))
            #expect(listing(path).isEmpty)
            let attributes = try FileManager.default.attributesOfItem(atPath: path)
            let mode = try #require(attributes[.posixPermissions] as? NSNumber)
            #expect(mode.intValue & 0o777 == 0o700)
        }
    }

    @Test("An existing folder is not changed")
    func existingFolderUnchanged() async throws {
        try await withTemporaryHome { home in
            let path = home + "/.claude-work"
            try FileManager.default.createDirectory(
                atPath: path + "/projects", withIntermediateDirectories: true)
            try Data("{}".utf8).write(to: URL(fileURLWithPath: path + "/settings.json"))
            let before = listing(path)
            let modeBefore =
                try FileManager.default.attributesOfItem(atPath: path)[
                    .posixPermissions] as? NSNumber

            await #expect(throws: AgentProfileFolderMaker.Failure.alreadyExists) {
                try await AgentProfileFolderMaker().make(at: path)
            }
            #expect(listing(path) == before)
            let modeAfter =
                try FileManager.default.attributesOfItem(atPath: path)[
                    .posixPermissions] as? NSNumber
            #expect(modeAfter == modeBefore)
        }
    }

    @Test("A missing parent throws and makes nothing")
    func missingParent() async {
        await withTemporaryHome { home in
            let path = home + "/missing/.claude-x"
            await #expect(throws: AgentProfileFolderMaker.Failure.parentMissing) {
                try await AgentProfileFolderMaker().make(at: path)
            }
            #expect(!FileManager.default.fileExists(atPath: home + "/missing"))
        }
    }

    @Test("Trash is refused for a folder Rafu did not make")
    func trashRefused() async {
        let calls = Mutex(0)
        let maker = AgentProfileFolderMaker(trashItem: { _ in calls.withLock { $0 += 1 } })
        let profile = AgentProfile(
            kind: .claude, name: "Work", configDirectory: "/Users/tester/.claude-work",
            createdByRafu: false)
        await #expect(throws: AgentProfileFolderMaker.Failure.notMadeByRafu) {
            try await maker.trash(profile)
        }
        #expect(calls.withLock { $0 } == 0)
    }

    @Test("Trash runs for a folder Rafu made")
    func trashAllowed() async throws {
        let trashed = Mutex<[String]>([])
        let maker = AgentProfileFolderMaker(trashItem: { url in
            trashed.withLock { $0.append(url.path) }
        })
        let profile = AgentProfile(
            kind: .codex, name: "Team", configDirectory: "/Users/tester/.codex-team",
            createdByRafu: true)
        try await maker.trash(profile)
        #expect(trashed.withLock { $0 } == ["/Users/tester/.codex-team"])
    }

    @Test("Undo removes only an empty folder")
    func undoMake() async throws {
        try await withTemporaryHome { home in
            let empty = home + "/.claude-a"
            let full = home + "/.claude-b"
            try await AgentProfileFolderMaker().make(at: empty)
            try FileManager.default.createDirectory(
                atPath: full, withIntermediateDirectories: false)
            try Data().write(to: URL(fileURLWithPath: full + "/file"))
            await AgentProfileFolderMaker().undoMake(at: empty)
            await AgentProfileFolderMaker().undoMake(at: full)
            #expect(!FileManager.default.fileExists(atPath: empty))
            #expect(FileManager.default.fileExists(atPath: full + "/file"))
        }
    }
}
