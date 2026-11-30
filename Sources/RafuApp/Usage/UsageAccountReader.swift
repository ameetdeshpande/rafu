import Foundation
import RafuCore
import Synchronization

// Usage for each agent profile (the decision record about agent profiles,
// ADR 0053). With no Connect ("level A") it reads local files only: a Codex
// profile gives the percent that Codex wrote into its newest rollout below
// `<profile folder>/sessions`; a Claude Code profile gives token totals from
// the transcripts below `<profile folder>/projects`. After a Connect for
// that profile ("level B"; the amendments to the decision records about
// usage network consent, ADR 0017, and connected usage refresh, ADR 0027)
// it first asks the provider's usage service with that profile's own token.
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

    /// The agent kind of a usage provider; `nil` for a provider that has
    /// no profile accounts.
    nonisolated init?(usageProvider: UsageProviderID) {
        switch usageProvider {
        case .claude: self = .claude
        case .codex: self = .codex
        default: return nil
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
    /// At most this many profile accounts are read with a network request in
    /// one refresh (the Connect limit, `UsageOAuthConnector`).
    static let maximumConnectedReads = UsageOAuthConnector.maximumConnectedAccounts

    typealias CredentialResolver =
        @Sendable (UsageAccountProfile, Date) async -> UsageProfileCredential

    private let readCodex: @Sendable (URL) -> (contents: String, modifiedAt: Date)?
    private let readClaude: @Sendable (Date, URL) -> [String]
    /// Network consent for one account (`UsageNetworkConsentStore`).
    let hasConsent: @Sendable (UsageAccountID) -> Bool
    private let resolveCredential: CredentialResolver
    private let httpClients: UsageAccountHTTPClients

    /// The closures are test seams; the defaults are the bounded readers of
    /// `LocalUsageFiles` (30 files, 256 KiB tail each, 7 days for Claude
    /// Code; one file, 256 KiB tail for Codex), the consent store, the
    /// profile credential resolver (`UsageRegistryReader.profileCredential`)
    /// and one `UsageHTTPClient` for each account.
    init(
        readCodex: @escaping @Sendable (URL) -> (contents: String, modifiedAt: Date)? = {
            LocalUsageFiles.newestCodexRolloutFile(sessionsDirectory: $0)
        },
        readClaude: @escaping @Sendable (Date, URL) -> [String] = {
            LocalUsageFiles.recentClaudeTranscriptLines(now: $0, projectsDirectory: $1)
        },
        hasConsent: @escaping @Sendable (UsageAccountID) -> Bool = {
            UsageNetworkConsentStore().hasConsent(for: $0)
        },
        resolveCredential: @escaping CredentialResolver = { profile, now in
            await UsageRegistryReader.profileCredential(profile, now: now)
        },
        httpClients: UsageAccountHTTPClients = UsageAccountHTTPClients()
    ) {
        self.readCodex = readCodex
        self.readClaude = readClaude
        self.hasConsent = hasConsent
        self.resolveCredential = resolveCredential
        self.httpClients = httpClients
    }

    /// Disconnect of one account: its HTTP client and 429 gate go.
    func forget(_ account: UsageAccountID) {
        httpClients.remove(account)
    }

    /// One reading for each profile of an enabled provider that has data, in
    /// the input order. A profile with no data gives nothing (a local read
    /// that finds no file is not an error). Stops between profiles when the
    /// task is cancelled. Local files only.
    @concurrent
    func read(
        _ profiles: [UsageAccountProfile], enabled: Set<UsageProviderID>, now: Date
    ) async -> [UsageAccountReading] {
        await read(profiles, enabled: enabled, connected: [], now: now).readings
    }

    /// As `read(_:enabled:now:)`, and each account in `connected` that has
    /// consent (at most `maximumConnectedReads`) is read with the provider's
    /// usage request first, with only that account's token. An
    /// authentication rejection, or no usable credential (for example the
    /// Keychain item is not found), falls back to the local files of that
    /// folder; any other failure is reported in `failedConnected` so the
    /// caller can keep the last exact numbers as stale.
    @concurrent
    func read(
        _ profiles: [UsageAccountProfile], enabled: Set<UsageProviderID>,
        connected: Set<UsageAccountID>, now: Date
    ) async -> UsageAccountReadResult {
        var result = UsageAccountReadResult()
        var connectedReads = 0
        for profile in profiles.prefix(Self.maximumProfiles) {
            if Task.isCancelled { break }
            guard enabled.contains(profile.kind.usageProvider) else { continue }
            let account = profile.accountID
            var noLimitCredit: String?
            if connected.contains(account), connectedReads < Self.maximumConnectedReads,
                hasConsent(account)
            {
                connectedReads += 1
                switch await readConnected(profile, now: now) {
                case .reading(let reading):
                    result.readings.append(reading)
                    continue
                case .failed:
                    result.failedConnected.insert(account)
                    continue
                case .noLimitWindows(let credit):
                    result.noLimitAccounts.insert(account)
                    noLimitCredit = credit
                case .credentialMissing:
                    result.missingCredential.insert(account)
                case .useLocalFiles:
                    break
                }
            }
            let local = readOne(profile, now: now)
            if let credit = noLimitCredit {
                result.readings.append(Self.withCredit(credit, local, profile, now: now))
            } else if let local {
                result.readings.append(local)
            }
        }
        return result
    }

    private enum ConnectedOutcome {
        case reading(UsageAccountReading)
        case failed
        case useLocalFiles
        /// The service answered with no 5-hour or weekly limit: the local
        /// numbers show, with a plain note, never 0 % or an error. `credit`
        /// is the monthly credit line when the answer has one.
        case noLimitWindows(credit: String?)
        /// The profile's sign-in is not there: local numbers, and Settings
        /// says "Connect again".
        case credentialMissing
    }

    /// The exact read of one profile account. The context is built for this
    /// account alone: its credential closure gives this account's token for
    /// this provider and `nil` for every other id, and its HTTP client (and
    /// so its 429 gate) belongs to this account. The host is the one fixed
    /// in the provider's strategy; nothing from the profile folder's
    /// settings is read.
    private func readConnected(_ profile: UsageAccountProfile, now: Date) async
        -> ConnectedOutcome
    {
        let credential: String
        switch await resolveCredential(profile, now) {
        case .token(let token): credential = token
        case .missing: return .credentialMissing
        case .unavailable: return .useLocalFiles
        }
        let account = profile.accountID
        let context = Self.connectedContext(
            for: account, credential: credential, http: httpClients.client(for: account), now: now)
        let strategy: any UsageFetchStrategy =
            switch profile.kind {
            case .claude: ClaudeOAuthStrategy()
            case .codex: CodexOAuthStrategy()
            }
        do {
            let snapshot = try await strategy.fetch(context)
            if snapshot.windows.isEmpty { return .noLimitWindows(credit: snapshot.costLine) }
            return .reading(
                UsageAccountReading(snapshot: Self.tagged(snapshot, profile), observedAt: now))
        } catch {
            if Task.isCancelled { return .failed }
            if error as? ClaudeOAuthStrategyError == .noLimitWindows {
                return .noLimitWindows(credit: nil)
            }
            return strategy.shouldFallback(on: error) ? .useLocalFiles : .failed
        }
    }

    /// The fetch context of one connected account. Internal for tests.
    static func connectedContext(
        for account: UsageAccountID, credential: String, http: UsageHTTPClient, now: Date
    ) -> UsageFetchContext {
        let provider = account.provider
        return UsageFetchContext(
            now: now,
            readFile: { _ in nil },
            http: http,
            credential: { $0 == provider ? credential : nil },
            cookieHeader: { _ in nil })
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

    /// The local reading of an account with the monthly credit line set on
    /// it, or a reading that has only the credit line when there is no
    /// local reading.
    private static func withCredit(
        _ credit: String, _ local: UsageAccountReading?, _ profile: UsageAccountProfile, now: Date
    ) -> UsageAccountReading {
        guard let local else {
            let snapshot = UsageSnapshot(
                providerID: profile.kind.usageProvider, windows: [], costLine: credit,
                identity: nil, source: .providerAPI)
            return UsageAccountReading(snapshot: tagged(snapshot, profile), observedAt: now)
        }
        let source = local.snapshot
        var snapshot = UsageSnapshot(
            providerID: source.providerID, windows: source.windows, costLine: credit,
            identity: source.identity, source: source.source)
        snapshot.accountID = source.accountID
        return UsageAccountReading(snapshot: snapshot, observedAt: local.observedAt)
    }

    private static func tagged(_ snapshot: UsageSnapshot, _ profile: UsageAccountProfile)
        -> UsageSnapshot
    {
        var tagged = snapshot
        tagged.accountID = profile.accountID
        return tagged
    }
}

/// Which profiles may Connect for exact percent: only a profile whose status
/// check says a subscription sign-in (Claude Code) or a ChatGPT sign-in
/// (Codex). What the usage service answers for a gateway, Console or single
/// sign-on profile is not verified, so those kinds get no Connect.
nonisolated enum UsageAccountConnectRule {
    static func requiredKindWord(for kind: AgentProfileKind) -> String {
        switch kind {
        case .claude: "Subscription"
        case .codex: "ChatGPT"
        }
    }

    static func isEligible(kind: AgentProfileKind, status: AgentProfileStatus?) -> Bool {
        guard let status, status.state == .signedIn else { return false }
        return status.kindWord == requiredKindWord(for: kind)
    }
}

/// The account part of one refresh.
nonisolated struct UsageAccountReadResult: Equatable, Sendable {
    var readings: [UsageAccountReading] = []
    /// Connected accounts whose exact read failed this time for a reason
    /// other than an authentication rejection (a 429, a time-out, a bad
    /// answer). The caller keeps their last numbers, marked stale.
    var failedConnected: Set<UsageAccountID> = []
    /// Connected accounts whose usage service answered with no 5-hour or
    /// weekly limit (for example an account with a monthly spend credit).
    /// Their local numbers are in `readings`.
    var noLimitAccounts: Set<UsageAccountID> = []
    /// Connected accounts whose sign-in was not found (for example no
    /// Keychain item for the profile's folder). Their local numbers are in
    /// `readings`.
    var missingCredential: Set<UsageAccountID> = []
}

/// One `UsageHTTPClient` for each account, kept for the life of the reader.
/// The 429 gate lives in the client, so a 429 for one account never gates
/// another account.
nonisolated final class UsageAccountHTTPClients: Sendable {
    private let make: @Sendable () -> UsageHTTPClient
    private let clients = Mutex<[UsageAccountID: UsageHTTPClient]>([:])

    init(make: @escaping @Sendable () -> UsageHTTPClient = { UsageHTTPClient() }) {
        self.make = make
    }

    func client(for account: UsageAccountID) -> UsageHTTPClient {
        clients.withLock { clients in
            if let client = clients[account] { return client }
            let client = make()
            clients[account] = client
            return client
        }
    }

    /// Drops the client of one account, and with it that account's 429
    /// gate (Disconnect). The next Connect starts with a new client.
    func remove(_ account: UsageAccountID) {
        _ = clients.withLock { $0.removeValue(forKey: account) }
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
