import Foundation
import RafuCore
import Synchronization
import Testing

@testable import RafuApp

/// A runner that starts no process. It counts the calls of each kind.
private final class CountingRunner: ConductorProbeCommandRunning, Sendable {
    private let calls = Mutex<[[String: String]]>([])

    var environments: [[String: String]] { calls.withLock { $0 } }

    func run(
        executableURL: URL, arguments: [String], environment: [String: String],
        outputPolicy: ConductorProbeOutputPolicy
    ) async -> ConductorProbeCommandOutcome {
        calls.withLock { $0.append(environment) }
        let folder = environment["CLAUDE_CONFIG_DIR"].map { #","configDirectory":"\#($0)""# } ?? ""
        let json =
            #"{"loggedIn":true,"authMethod":"oauth","apiProvider":"firstParty","subscriptionType":"max","email":"a@example.com"\#(folder)}"#
        return .completed(
            ConductorProbeCompletion(
                terminationStatus: 0, standardOutput: Data(json.utf8), standardError: Data()))
    }
}

/// File access with fixed answers. It counts each read of file content.
private final class FakeFiles: AgentProfileFileAccess, Sendable {
    private let entries: [String: [String]]
    private let folders: Set<String>
    private let regularFiles: Set<String>
    private let reads = Mutex<[(String, Int)]>([])

    init(entries: [String: [String]], folders: Set<String> = [], regularFiles: Set<String> = []) {
        self.entries = entries
        self.folders = folders
        self.regularFiles = regularFiles
    }

    var recordedReads: [(String, Int)] { reads.withLock { $0 } }

    func entryNames(inFolder path: String) -> [String]? { entries[path] }
    func isDirectory(_ path: String) -> Bool { folders.contains(path) }
    func isRegularFile(_ path: String) -> Bool { regularFiles.contains(path) }
    func readPrefix(_ path: String, maxBytes: Int) -> Data? {
        reads.withLock { $0.append((path, maxBytes)) }
        return Data("export CLAUDE_CONFIG_DIR=\"$HOME/.claude-x\"\nexec claude\n".utf8)
    }
}

@MainActor
private final class Clock {
    var now = Date(timeIntervalSince1970: 10_000)
}

@MainActor
private struct Harness {
    let model: AgentProfilesModel
    let store: AgentProfileStore
    let runner: CountingRunner
    let clock: Clock
    let suiteName: String

    func cleanUp() {
        TestDefaultsSuite.remove(suiteName)
    }
}

@MainActor
private func harness(
    home: String = "/Users/tester",
    files: any AgentProfileFileAccess = FakeFiles(entries: [:]),
    roots: [String] = [],
    emailOn: Bool = false
) -> Harness {
    let suiteName = TestDefaultsSuite.name("agent-profiles-model")
    let store = AgentProfileStore(defaults: UserDefaults(suiteName: suiteName)!)
    let runner = CountingRunner()
    let clock = Clock()
    let box = EmailBox(emailOn)
    let executable: @Sendable (AgentProfileKind) async -> URL? = { kind in
        URL(fileURLWithPath: "/opt/tools/bin/\(kind.rawValue)")
    }
    let checker = AgentProfileChecker(
        runner: runner, executable: executable, isDirectory: { _ in true }, home: home,
        userName: "tester", now: { Date(timeIntervalSince1970: 10_000) })
    let model = AgentProfilesModel(
        store: store,
        dependencies: AgentProfilesModel.Dependencies(
            checker: checker,
            folderMaker: AgentProfileFolderMaker(trashItem: { _ in }),
            files: files,
            executable: executable,
            home: home,
            now: { clock.now },
            workspaceRoots: { roots },
            emailIsOn: { box.isOn }))
    return Harness(
        model: model, store: store, runner: runner, clock: clock, suiteName: suiteName)
}

private final class EmailBox: Sendable {
    let isOn: Bool
    init(_ isOn: Bool) { self.isOn = isOn }
}

private func temporaryHome() throws -> String {
    let root = FileManager.default.temporaryDirectory
        .appendingPathComponent("rafu-profiles-model-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    return root.path
}

@MainActor
@Suite("Agent profiles model")
struct AgentProfilesModelTests {
    @Test("Create with a new folder makes it and marks it as made by Rafu")
    func createWithNewFolder() async throws {
        let home = try temporaryHome()
        defer { try? FileManager.default.removeItem(atPath: home) }
        let subject = harness(home: home, files: AgentProfileLocalFileAccess())
        defer { subject.cleanUp() }
        let icon = AgentProfileIcon(kind: .symbol, value: "briefcase", tint: "info")
        let profile = try await subject.model.create(
            .init(
                kind: .claude, name: "Personal", icon: icon,
                folder: .makeNew(subject.model.suggestedFolder(kind: .claude, name: "Personal")),
                signIn: .subscription)
        ).get()
        #expect(profile.configDirectory == home + "/.claude-personal")
        #expect(profile.createdByRafu)
        #expect(profile.icon == icon)
        #expect(profile.expectedSignIn == .subscription)
        #expect(AgentProfileStore.folderExists(profile.configDirectory))
        #expect(
            try FileManager.default.contentsOfDirectory(atPath: profile.configDirectory).isEmpty)
    }

    @Test("A new folder that exists is reported, not changed, and no profile is added")
    func createWhenFolderExists() async throws {
        let home = try temporaryHome()
        defer { try? FileManager.default.removeItem(atPath: home) }
        try FileManager.default.createDirectory(
            atPath: home + "/.claude-work/projects", withIntermediateDirectories: true)
        let subject = harness(home: home, files: AgentProfileLocalFileAccess())
        defer { subject.cleanUp() }
        let result = await subject.model.create(
            .init(kind: .claude, name: "Work", folder: .makeNew("~/.claude-work")))
        #expect(result == .failure(.folderExists(home + "/.claude-work")))
        #expect(subject.store.profiles.isEmpty)
        #expect(
            try FileManager.default.contentsOfDirectory(atPath: home + "/.claude-work") == [
                "projects"
            ])

        let adopted = try await subject.model.create(
            .init(kind: .claude, name: "Work", folder: .existing(home + "/.claude-work"))
        ).get()
        #expect(!adopted.createdByRafu)
    }

    @Test("Name in use, the default folder, a workspace folder and a folder in use are refused")
    func refusals() async throws {
        let home = try temporaryHome()
        defer { try? FileManager.default.removeItem(atPath: home) }
        let workspace = home + "/project"
        try FileManager.default.createDirectory(
            atPath: workspace + "/.claude-in", withIntermediateDirectories: true)
        try FileManager.default.createDirectory(
            atPath: home + "/.claude-a", withIntermediateDirectories: true)
        let subject = harness(home: home, files: AgentProfileLocalFileAccess(), roots: [workspace])
        defer { subject.cleanUp() }
        _ = try await subject.model.create(
            .init(kind: .claude, name: "Work", folder: .existing(home + "/.claude-a"))
        ).get()

        let nameInUse = await subject.model.create(
            .init(kind: .claude, name: "work", folder: .makeNew("~/.claude-b")))
        #expect(nameInUse == .failure(.invalid(.nameInUse)))
        #expect(!FileManager.default.fileExists(atPath: home + "/.claude-b"))
        #expect(
            subject.model.message(for: .invalid(.nameInUse), kind: .claude, folder: nil)
                == "Another Claude Code profile has this name.")

        let defaultFolder = await subject.model.create(
            .init(kind: .claude, name: "D", folder: .makeNew("~/.claude")))
        #expect(defaultFolder == .failure(.invalid(.folderIsDefaultAccount)))

        let inWorkspace = await subject.model.create(
            .init(kind: .claude, name: "W", folder: .existing(workspace + "/.claude-in")))
        #expect(inWorkspace == .failure(.invalid(.folderInWorkspace)))

        let inUse = await subject.model.create(
            .init(kind: .claude, name: "Other", folder: .existing(home + "/.claude-a")))
        #expect(inUse == .failure(.invalid(.folderInUse)))
        #expect(
            subject.model.message(for: .invalid(.folderInUse), kind: .claude, folder: "~/.claude-a")
                == "The profile Work already uses this folder.")
    }

    @Test("Rename keeps the id; the icon changes; remove keeps the folder")
    func renameIconRemove() async throws {
        let home = try temporaryHome()
        defer { try? FileManager.default.removeItem(atPath: home) }
        let subject = harness(home: home, files: AgentProfileLocalFileAccess())
        defer { subject.cleanUp() }
        let profile = try await subject.model.create(
            .init(kind: .codex, name: "Team", folder: .makeNew("~/.codex-team"))
        ).get()

        let renamed = try subject.model.rename(profile.id, to: "Team 2").get()
        #expect(renamed.id == profile.id)
        #expect(renamed.configDirectory == profile.configDirectory)

        let icon = AgentProfileIcon(kind: .emoji, value: "🚀")
        #expect(try subject.model.changeIcon(profile.id, to: icon).get().icon == icon)
        #expect(subject.store.profile(id: profile.id)?.icon == icon)
        // A new store on the same defaults reads the icon back.
        let reread = AgentProfileStore(defaults: UserDefaults(suiteName: subject.suiteName)!)
        #expect(reread.profile(id: profile.id)?.icon == icon)

        #expect(await subject.model.remove(profile.id, moveToTrash: false))
        #expect(subject.store.profiles.isEmpty)
        #expect(AgentProfileStore.folderExists(profile.configDirectory))
    }

    @Test("Check stale checks only old results")
    func checkStale() async throws {
        let subject = harness()
        defer { subject.cleanUp() }
        subject.model.checkStale()
        await subject.model.waitForChecks()
        // Two Default rows, one for each kind.
        #expect(subject.runner.environments.count == 2)

        subject.clock.now = subject.clock.now.addingTimeInterval(5 * 60)
        subject.model.checkStale()
        await subject.model.waitForChecks()
        #expect(subject.runner.environments.count == 2)

        subject.clock.now = subject.clock.now.addingTimeInterval(6 * 60)
        subject.model.checkStale()
        await subject.model.waitForChecks()
        #expect(subject.runner.environments.count == 4)
    }

    @Test("The email is asked only with the switch on")
    func emailOnlyWithSwitch() async throws {
        let off = harness(emailOn: false)
        defer { off.cleanUp() }
        off.model.checkAll()
        await off.model.waitForChecks()
        for row in off.model.allRows {
            #expect(off.model.state(of: row).status?.state == .signedIn)
            #expect(off.model.state(of: row).status?.email == nil)
        }

        let on = harness(emailOn: true)
        defer { on.cleanUp() }
        let row = AgentProfilesModel.Row(target: .default(.claude))
        on.model.check(row)
        await on.model.waitForChecks()
        #expect(on.model.state(of: row).status?.email == "a@example.com")
        // The email never reaches user defaults.
        let stored = UserDefaults(suiteName: on.suiteName)?.dictionaryRepresentation() ?? [:]
        #expect(!String(describing: stored).contains("a@example.com"))
    }

    @Test("The found folder scan lists names and reads no file")
    func foundFoldersReadNoFile() async {
        let home = "/Users/tester"
        let files = FakeFiles(
            entries: [
                home: [".claude", ".claude-work", ".codex-team", ".claude-file", "Documents"]
            ],
            folders: [home + "/.claude-work", home + "/.codex-team"])
        let subject = harness(home: home, files: files)
        defer { subject.cleanUp() }
        await subject.model.scanFoundFolders()
        #expect(subject.model.foundFolders.map(\.folderName) == [".claude-work", ".codex-team"])
        #expect(subject.model.foundFolders.first?.suggestedName == "Work")
        #expect(files.recordedReads.isEmpty)
    }

    @Test("The launcher scan reads at most 4 KiB of at most 64 regular files")
    func launcherLimits() async {
        let home = "/Users/tester"
        let bin = home + "/.local/bin"
        let names = (0..<80).map { String(format: "claude-p%02d", $0) } + ["other", "codex-dir"]
        let regular = Set(names.filter { $0.hasPrefix("claude-") }.map { bin + "/" + $0 })
        let files = FakeFiles(entries: [bin: names], regularFiles: regular)
        let subject = harness(home: home, files: files)
        defer { subject.cleanUp() }
        await subject.model.scanLaunchers()
        let reads = files.recordedReads
        #expect(reads.count == 64)
        #expect(reads.allSatisfy { $0.1 == 4_096 })
        #expect(!reads.contains { $0.0.hasSuffix("/other") || $0.0.hasSuffix("/codex-dir") })
        #expect(subject.model.launchers.count == 64)
        #expect(subject.model.launchers.first?.folder == home + "/.claude-x")
        #expect(subject.model.launchers.first?.suggestedName == "P00")
        #expect(subject.model.launcherScanState == .scanned)
    }

    @Test("A launcher's extra unset names are those a profile does not remove")
    func extraUnsetNames() {
        let launcher = AgentProfilesModel.FoundLauncher(
            fileName: "claude-work", kind: .claude, suggestedName: "Work",
            scan: AgentProfileLauncherScanResult(
                folder: .absent, unsetNames: ["ANTHROPIC_API_KEY", "AWS_PROFILE"],
                execsByName: true, execsByPath: false))
        #expect(launcher.extraUnsetNames == ["AWS_PROFILE"])
        #expect(launcher.folder == nil)
    }

    @Test("Remove sheet offers the Trash only for a folder Rafu made")
    func trashOffer() {
        let made = AgentProfile(
            kind: .claude, name: "A", configDirectory: "/Users/t/.claude-a", createdByRafu: true)
        let found = AgentProfile(kind: .claude, name: "B", configDirectory: "/Users/t/.claude-b")
        #expect(AgentProfileRemoveSheet.offersTrash(for: made))
        #expect(!AgentProfileRemoveSheet.offersTrash(for: found))
        #expect(
            AgentProfileRemoveSheet.message(for: found, home: "/Users/t")
                .contains("The folder ~/.claude-b and your sign-in stay on this Mac."))
    }

    @Test("The primary action is Sign In only when signed out or expired")
    func primaryAction() {
        let now = Date()
        #expect(AgentProfileRow.primaryAction(for: .notChecked) == .check)
        #expect(
            AgentProfileRow.primaryAction(
                for: .checked(AgentProfileStatus(state: .signedOut), at: now)) == .signIn)
        #expect(
            AgentProfileRow.primaryAction(
                for: .checked(AgentProfileStatus(state: .expired), at: now)) == .signIn)
        #expect(
            AgentProfileRow.primaryAction(
                for: .checked(AgentProfileStatus(state: .folderMissing), at: now)) == .check)
        #expect(
            AgentProfileStatusPresentation.accessibilityLabel(
                name: "Personal", kind: .claude,
                state: .checked(AgentProfileStatus(state: .signedIn), at: now), email: nil,
                folder: "~/.claude-personal")
                == "Personal, Claude Code profile, Signed in, folder ~/.claude-personal")
    }

    @Test("Status words and help lines follow the plan's table")
    func statusTexts() {
        let now = Date(timeIntervalSince1970: 1_000)
        let missing = AgentProfileCheckState.checked(
            AgentProfileStatus(state: .folderMissing), at: now)
        #expect(AgentProfileStatusPresentation.word(missing) == "Folder is missing")
        #expect(AgentProfileStatusPresentation.symbol(missing) == "folder.badge.questionmark")
        #expect(
            AgentProfileStatusPresentation.help(
                missing, kind: .claude, folder: "/Users/t/.claude-personal", home: "/Users/t",
                expectedSignIn: nil, now: now)
                == "Rafu cannot find ~/.claude-personal. Connect the disk or remove the profile.")
        #expect(AgentProfileStatusPresentation.word(.notChecked) == "Not checked")
        #expect(AgentProfileStatusPresentation.symbol(.checking) == nil)

        let other = AgentProfileCheckState.checked(
            AgentProfileStatus(state: .signedIn, kindWord: "Subscription"), at: now)
        let help = AgentProfileStatusPresentation.help(
            other, kind: .claude, folder: nil, home: "/Users/t", expectedSignIn: .console,
            now: now.addingTimeInterval(120))
        #expect(help?.hasPrefix("Checked ") == true)
        #expect(help?.hasSuffix("Not the sign-in kind you selected.") == true)
    }
}
