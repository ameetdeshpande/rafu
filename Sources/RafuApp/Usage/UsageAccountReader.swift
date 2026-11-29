import Foundation
import RafuCore

// Usage for each agent profile, from local files only (the decision record
// about agent profiles, ADR 0053; the plan's "level A"). No credential, no
// Keychain item and no network request: a Codex profile gives the percent
// that Codex wrote into its newest rollout below `<profile folder>/sessions`;
// a Claude Code profile gives token totals from the transcripts below
// `<profile folder>/projects`. Exact percent for a profile needs a Connect
// for that profile, which is a later package.
//
// Every type here is `nonisolated` in its PRIMARY declaration (see
// `UsageProviderCore.swift`), because the read runs off the main actor.

extension AgentProfileKind {
    /// The usage provider of this agent kind.
    nonisolated var usageProvider: UsageProviderID {
        switch self {
        case .claude: .claude
        case .codex: .codex
        }
    }

    /// "Claude" or "Codex": the short agent word of a numbered label.
    nonisolated var usageShortName: String {
        switch self {
        case .claude: "Claude"
        case .codex: "Codex"
        }
    }
}

/// The part of a profile that the usage read needs, copied off the store so
/// it can cross to the read task. No name and no icon: those are read from
/// the store when a card draws, so a rename shows at once.
nonisolated struct UsageAccountProfile: Equatable, Sendable {
    let id: UUID
    let kind: AgentProfileKind
    /// The stored folder text, exactly as the profile keeps it.
    let folder: String

    init(id: UUID, kind: AgentProfileKind, folder: String) {
        self.id = id
        self.kind = kind
        self.folder = folder
    }

    init(_ profile: AgentProfile) {
        self.init(id: profile.id, kind: profile.kind, folder: profile.configDirectory)
    }

    var accountID: UsageAccountID {
        UsageAccountID(provider: kind.usageProvider, profileID: id)
    }
}

/// One profile account's numbers and the time they were true.
nonisolated struct UsageAccountReading: Equatable, Sendable {
    /// `accountID` is set to the profile's account.
    let snapshot: UsageSnapshot
    /// The read time for Claude Code token totals. For Codex, the time the
    /// newest rollout last changed (the account's last Codex turn), so the
    /// card shows the real age and the pace rule says "unknown" for old data.
    let observedAt: Date
}

/// Reads one snapshot for each profile, one profile after the other, in one
/// task. The profile folder is the only root it reads for its account: it
/// opens `<folder>/sessions` or `<folder>/projects` only, and refuses either
/// when it is a symbolic link, so a link can not move the read out of the
/// folder. (The file walker itself does not go into linked folders.)
nonisolated struct UsageAccountReader: Sendable {
    /// The profile store's limit (`AgentProfileStore.limit`).
    static let maximumProfiles = 16

    private let readCodex: @Sendable (URL) -> (contents: String, modifiedAt: Date)?
    private let readClaude: @Sendable (Date, URL) -> [String]

    /// The closures are test seams; the defaults are the bounded readers of
    /// `LocalUsageFiles` (30 files, 256 KiB tail each, 7 days for Claude
    /// Code; one file, 256 KiB tail for Codex).
    init(
        readCodex: @escaping @Sendable (URL) -> (contents: String, modifiedAt: Date)? = {
            LocalUsageFiles.newestCodexRolloutFile(sessionsDirectory: $0)
        },
        readClaude: @escaping @Sendable (Date, URL) -> [String] = {
            LocalUsageFiles.recentClaudeTranscriptLines(now: $0, projectsDirectory: $1)
        }
    ) {
        self.readCodex = readCodex
        self.readClaude = readClaude
    }

    /// One reading for each profile of an enabled provider that has data, in
    /// the input order. A profile with no data gives nothing (a local read
    /// that finds no file is not an error). Stops between profiles when the
    /// task is cancelled.
    @concurrent
    func read(
        _ profiles: [UsageAccountProfile], enabled: Set<UsageProviderID>, now: Date
    ) async -> [UsageAccountReading] {
        var readings: [UsageAccountReading] = []
        for profile in profiles.prefix(Self.maximumProfiles) {
            if Task.isCancelled { break }
            guard enabled.contains(profile.kind.usageProvider),
                let reading = readOne(profile, now: now)
            else { continue }
            readings.append(reading)
        }
        return readings
    }

    private func readOne(_ profile: UsageAccountProfile, now: Date) -> UsageAccountReading? {
        guard profile.folder.hasPrefix("/") else { return nil }
        let root = URL(fileURLWithPath: profile.folder, isDirectory: true)
        switch profile.kind {
        case .codex:
            guard let sessions = Self.childFolder(root, "sessions"),
                let file = readCodex(sessions),
                let snapshot = CodexLocalRolloutStrategy.parse(
                    rolloutContents: file.contents, now: now)
            else { return nil }
            return UsageAccountReading(
                snapshot: Self.tagged(snapshot, profile), observedAt: min(file.modifiedAt, now))
        case .claude:
            guard let projects = Self.childFolder(root, "projects"),
                let snapshot = ClaudeLocalTranscriptStrategy.parse(
                    transcriptLines: readClaude(now, projects), now: now)
            else { return nil }
            return UsageAccountReading(snapshot: Self.tagged(snapshot, profile), observedAt: now)
        }
    }

    /// `<root>/<name>` when it is a real folder and not a symbolic link.
    /// The URL has no end slash, so the check does not follow a link.
    static func childFolder(_ root: URL, _ name: String) -> URL? {
        let url = root.appending(path: name, directoryHint: .notDirectory)
        guard
            let values = try? url.resourceValues(forKeys: [.isSymbolicLinkKey, .isDirectoryKey]),
            values.isSymbolicLink != true, values.isDirectory == true
        else { return nil }
        return url
    }

    private static func tagged(_ snapshot: UsageSnapshot, _ profile: UsageAccountProfile)
        -> UsageSnapshot
    {
        var tagged = snapshot
        tagged.accountID = profile.accountID
        return tagged
    }
}

/// Which profile accounts one refresh reads. A Codex profile is one file and
/// is read at each refresh. A Claude Code profile is up to 30 files of
/// 256 KiB and costs more than the 100 ms budget of one refresh (measured:
/// about 2.3 s for each profile on a worst-case set of full files, Release),
/// so Claude Code profiles are read at every second refresh. A forced
/// refresh (the refresh button, Settings) and a change of the Claude Code
/// profile list read them at once. Between reads the last Claude Code
/// numbers stay.
nonisolated struct UsageAccountCadence: Equatable, Sendable {
    private var skipsNextClaudeRead = false
    private var lastClaudeProfiles: [UsageAccountProfile] = []

    /// The profiles to read now, and whether the last Claude Code readings
    /// stay (`true` when this refresh skips them).
    mutating func plan(_ profiles: [UsageAccountProfile], force: Bool) -> (
        read: [UsageAccountProfile], keepsClaude: Bool
    ) {
        let claude = profiles.filter { $0.kind == .claude }
        let readsClaude =
            claude.isEmpty || force || !skipsNextClaudeRead || claude != lastClaudeProfiles
        skipsNextClaudeRead = readsClaude && !claude.isEmpty
        if readsClaude { lastClaudeProfiles = claude }
        return (
            readsClaude ? profiles : profiles.filter { $0.kind != .claude },
            !readsClaude
        )
    }
}

/// One profile account's card: the words and the icon of its head, and the
/// usual card model. Built by `NotchCompanionModel.usageAccountCards`.
nonisolated struct UsageAccountCardModel: Identifiable, Equatable, Sendable {
    let account: UsageAccountID
    /// The profile name, or "Claude 1" with the names switch off.
    let label: String
    /// `nil` with the names switch off: no icon outside Settings.
    let icon: AgentProfileIcon?
    let card: UsageProviderCardModel

    var id: UsageAccountID { account }
}

/// The words for an account on the notch, the menu bar and widgets.
nonisolated enum UsageAccountLabels {
    /// The default account's word, shown only when the agent also has a
    /// profile account.
    static let defaultLabel = "Default"

    /// The profile's name, or "Claude 1", "Codex 2" with the names switch
    /// off: numbered in store order among the profiles of the same agent.
    /// The default account has no number.
    static func label(for profile: AgentProfile, profiles: [AgentProfile], showsNames: Bool)
        -> String
    {
        guard !showsNames else { return profile.name }
        let sameKind = profiles.filter { $0.kind == profile.kind }
        let number = (sameKind.firstIndex { $0.id == profile.id } ?? sameKind.count) + 1
        return "\(profile.kind.usageShortName) \(number)"
    }
}
