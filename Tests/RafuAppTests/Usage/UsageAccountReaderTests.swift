import Foundation
import RafuCore
import Synchronization
import Testing

@testable import RafuApp

// Usage for each agent profile (the decision record about agent profiles,
// ADR 0053). Temporary folders stand in for profile folders; no test reads
// the home folder, a credential or the network.

private func temporaryFolder() throws -> URL {
    let url = FileManager.default.temporaryDirectory
        .appending(path: "rafu-usage-accounts-\(UUID().uuidString)", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

private func codexRolloutLine(primary: Double, secondary: Double) -> String {
    #"{"timestamp":"2026-11-29T10:00:00.000Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":\#(primary),"window_minutes":300},"secondary":{"used_percent":\#(secondary),"window_minutes":10080}}}}"#
}

private func claudeTranscriptLine(at date: Date, tokens: Int) -> String {
    let formatter = ISO8601DateFormatter()
    formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    return
        #"{"timestamp":"\#(formatter.string(from: date))","message":{"usage":{"input_tokens":\#(tokens),"output_tokens":0}}}"#
}

/// Writes `<folder>/sessions/2026/11/29/rollout-<n>.jsonl`.
private func writeCodexRollout(in folder: URL, primary: Double, secondary: Double) throws {
    let day = folder.appending(path: "sessions/2026/11/29", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: day, withIntermediateDirectories: true)
    try (codexRolloutLine(primary: primary, secondary: secondary) + "\n").write(
        to: day.appending(path: "rollout-\(UUID().uuidString).jsonl"), atomically: true,
        encoding: .utf8)
}

/// Writes `<folder>/projects/demo/<n>.jsonl`.
private func writeClaudeTranscript(in folder: URL, now: Date, tokens: Int) throws {
    let project = folder.appending(path: "projects/demo", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: project, withIntermediateDirectories: true)
    try (claudeTranscriptLine(at: now.addingTimeInterval(-600), tokens: tokens) + "\n").write(
        to: project.appending(path: "\(UUID().uuidString).jsonl"), atomically: true,
        encoding: .utf8)
}

@Suite struct UsageAccountReaderTests {
    @Test func codexProfileGivesPercentFromItsOwnRollout() async throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        try writeCodexRollout(in: folder, primary: 42, secondary: 7)
        let profile = UsageAccountProfile(id: UUID(), kind: .codex, folder: folder.path)
        let now = Date()

        let readings = await UsageAccountReader().read([profile], enabled: [.codex], now: now)

        #expect(readings.count == 1)
        let reading = try #require(readings.first)
        #expect(reading.snapshot.account == profile.accountID)
        #expect(reading.snapshot.windows.map(\.percent) == [42, 7])
        #expect(reading.snapshot.source == .localReport)
        // The age is the rollout's last change, never later than now.
        #expect(reading.observedAt <= now)
        #expect(now.timeIntervalSince(reading.observedAt) < 60)
    }

    @Test func claudeProfileGivesTokenTotalsAndNoPercent() async throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        let now = Date()
        try writeClaudeTranscript(in: folder, now: now, tokens: 1_200)
        let profile = UsageAccountProfile(id: UUID(), kind: .claude, folder: folder.path)

        let readings = await UsageAccountReader().read([profile], enabled: [.claude], now: now)

        let snapshot = try #require(readings.first?.snapshot)
        #expect(snapshot.account == profile.accountID)
        #expect(snapshot.windows.allSatisfy { $0.percent == nil })
        #expect(snapshot.windows.first?.tokens == 1_200)
        #expect(snapshot.source == .localEstimate)
    }

    @Test func emptyFolderGivesNothing() async throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        let profiles = [
            UsageAccountProfile(id: UUID(), kind: .codex, folder: folder.path),
            UsageAccountProfile(id: UUID(), kind: .claude, folder: folder.path),
        ]
        let readings = await UsageAccountReader().read(
            profiles, enabled: [.claude, .codex], now: Date())
        #expect(readings.isEmpty)
    }

    @Test func aDisabledProviderIsNotRead() async throws {
        let folder = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: folder) }
        try writeCodexRollout(in: folder, primary: 42, secondary: 7)
        let profile = UsageAccountProfile(id: UUID(), kind: .codex, folder: folder.path)
        let readings = await UsageAccountReader().read([profile], enabled: [.claude], now: Date())
        #expect(readings.isEmpty)
    }

    @Test func readsNoFolderOutsideTheProfileFolder() async throws {
        let root = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: root) }
        let personal = root.appending(path: "personal", directoryHint: .isDirectory)
        let other = root.appending(path: "other", directoryHint: .isDirectory)
        let linked = root.appending(path: "linked", directoryHint: .isDirectory)
        try writeCodexRollout(in: personal, primary: 20, secondary: 5)
        // A marker account next to it: its 99 percent must never show.
        try writeCodexRollout(in: other, primary: 99, secondary: 99)
        // A profile whose `sessions` is a link to the marker account.
        try FileManager.default.createDirectory(at: linked, withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(
            at: linked.appending(path: "sessions"),
            withDestinationURL: other.appending(path: "sessions"))

        let opened = Mutex<[String]>([])
        let reader = UsageAccountReader(
            readCodex: { url in
                opened.withLock { $0.append(url.path) }
                return LocalUsageFiles.newestCodexRolloutFile(sessionsDirectory: url)
            },
            readClaude: { now, url in
                opened.withLock { $0.append(url.path) }
                return LocalUsageFiles.recentClaudeTranscriptLines(
                    now: now, projectsDirectory: url)
            })
        let profiles = [
            UsageAccountProfile(id: UUID(), kind: .codex, folder: personal.path),
            UsageAccountProfile(id: UUID(), kind: .codex, folder: linked.path),
            UsageAccountProfile(id: UUID(), kind: .claude, folder: personal.path),
        ]

        let readings = await reader.read(profiles, enabled: [.claude, .codex], now: Date())

        #expect(readings.map(\.snapshot.windows.first?.percent) == [20])
        let paths = opened.withLock { $0 }
        // Only `<personal>/sessions` was opened: the linked `sessions` and
        // the missing `projects` were refused before any read, and no
        // default folder (`~/.codex`, `~/.claude`) was touched.
        #expect(paths == [personal.appending(path: "sessions").path])
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        #expect(
            !paths.contains { $0.hasPrefix(home + "/.codex") || $0.hasPrefix(home + "/.claude") })
    }

    @Test func sixteenProfilesFinishAndMoreAreIgnored() async throws {
        let root = try temporaryFolder()
        defer { try? FileManager.default.removeItem(at: root) }
        var profiles: [UsageAccountProfile] = []
        for index in 0..<18 {
            let folder = root.appending(path: "p\(index)", directoryHint: .isDirectory)
            try writeCodexRollout(in: folder, primary: Double(index), secondary: 1)
            profiles.append(UsageAccountProfile(id: UUID(), kind: .codex, folder: folder.path))
        }
        let readings = await UsageAccountReader().read(profiles, enabled: [.codex], now: Date())
        #expect(readings.count == UsageAccountReader.maximumProfiles)
        #expect(readings.map(\.snapshot.account) == profiles.prefix(16).map(\.accountID))
    }

    @Test func aRelativeFolderIsNotRead() async {
        let reader = UsageAccountReader(
            readCodex: { _ in
                Issue.record("read a relative folder")
                return nil
            },
            readClaude: { _, _ in
                Issue.record("read a relative folder")
                return []
            })
        let readings = await reader.read(
            [UsageAccountProfile(id: UUID(), kind: .codex, folder: "relative/path")],
            enabled: [.codex], now: Date())
        #expect(readings.isEmpty)
    }

    // MARK: Labels

    @Test func labelsUseNamesOrNumbersInStoreOrder() {
        let work = AgentProfile(kind: .claude, name: "Work", configDirectory: "/tmp/w")
        let codex = AgentProfile(kind: .codex, name: "Side", configDirectory: "/tmp/s")
        let personal = AgentProfile(kind: .claude, name: "Personal", configDirectory: "/tmp/p")
        let all = [work, codex, personal]

        #expect(
            UsageAccountLabels.label(for: personal, profiles: all, showsNames: true) == "Personal")
        #expect(UsageAccountLabels.label(for: work, profiles: all, showsNames: false) == "Claude 1")
        #expect(
            UsageAccountLabels.label(for: personal, profiles: all, showsNames: false) == "Claude 2")
        #expect(UsageAccountLabels.label(for: codex, profiles: all, showsNames: false) == "Codex 1")
        #expect(UsageAccountLabels.defaultLabel == "Default")
    }

    @Test func namesSwitchDefaultsOnAndHasATestOverride() {
        let suite = TestDefaultsSuite.name("UsageAccountReaderTests")
        let defaults = UserDefaults(suiteName: suite)!
        defer { TestDefaultsSuite.remove(suite) }
        #expect(UsageProfileNamesPreference.isOn(defaults))
        defaults.set(false, forKey: UsageProfileNamesPreference.key)
        #expect(!UsageProfileNamesPreference.isOn(defaults))
        UsageProfileNamesPreference.$override.withValue(.init(true)) {
            #expect(UsageProfileNamesPreference.isOn(defaults))
        }
    }

    // MARK: Snapshot key

    @Test func aSnapshotWithNoAccountIsTheDefaultAccount() {
        var snapshot = UsageSnapshot(
            providerID: .codex, windows: [], costLine: nil, identity: nil)
        #expect(snapshot.accountID == nil)
        #expect(snapshot.account == UsageAccountID(provider: .codex))
        #expect(snapshot.account.isDefault)
        let id = UUID()
        snapshot.accountID = UsageAccountID(provider: .codex, profileID: id)
        #expect(snapshot.account.profileID == id)
        #expect(!snapshot.account.isDefault)
    }

    // MARK: Cadence

    @Test func claudeProfilesAreReadAtEverySecondRefresh() {
        let claude = UsageAccountProfile(id: UUID(), kind: .claude, folder: "/tmp/c")
        let codex = UsageAccountProfile(id: UUID(), kind: .codex, folder: "/tmp/x")
        var cadence = UsageAccountCadence()

        let first = cadence.plan([claude, codex], force: false)
        #expect(first.read == [claude, codex] && !first.keepsClaude)
        let second = cadence.plan([claude, codex], force: false)
        #expect(second.read == [codex] && second.keepsClaude)
        let third = cadence.plan([claude, codex], force: false)
        #expect(third.read == [claude, codex] && !third.keepsClaude)
        // A forced refresh reads at once.
        #expect(cadence.plan([claude, codex], force: true).read == [claude, codex])
        // A new Claude Code profile reads at once.
        let added = UsageAccountProfile(id: UUID(), kind: .claude, folder: "/tmp/d")
        #expect(cadence.plan([claude, added, codex], force: false).read.count == 3)
    }

    @Test func codexOnlyProfilesAreReadAtEachRefresh() {
        let codex = UsageAccountProfile(id: UUID(), kind: .codex, folder: "/tmp/x")
        var cadence = UsageAccountCadence()
        for _ in 0..<3 {
            let plan = cadence.plan([codex], force: false)
            #expect(plan.read == [codex] && !plan.keepsClaude)
        }
    }
}
