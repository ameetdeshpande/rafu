import Foundation

/// Which agent CLI a profile belongs to. The raw values are the bridge
/// provider words. The app target maps each case to its roster id
/// (`AgentProfileKind.cli`), because the roster type lives in the app target.
public nonisolated enum AgentProfileKind: String, Codable, CaseIterable, Sendable {
    case claude
    case codex

    public var displayName: String {
        switch self {
        case .claude: "Claude Code"
        case .codex: "Codex"
        }
    }

    /// The one environment variable that moves the CLI to another account
    /// folder.
    public var folderVariable: String {
        switch self {
        case .claude: "CLAUDE_CONFIG_DIR"
        case .codex: "CODEX_HOME"
        }
    }

    /// The folder name of the default account, inside the home folder.
    public var defaultFolderName: String {
        switch self {
        case .claude: ".claude"
        case .codex: ".codex"
        }
    }

    /// The fixed list of variables that would make the CLI ignore the signed-in
    /// account of the profile folder (an API key, a gateway, a cloud route or a
    /// token). A profile removes them from the environment of its agent when
    /// `cleansProviderVariables` is on.
    public var removedVariables: [String] {
        switch self {
        case .claude:
            [
                "ANTHROPIC_BASE_URL", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY",
                "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_OAUTH_TOKEN",
            ]
        case .codex:
            ["OPENAI_API_KEY", "CODEX_API_KEY", "OPENAI_BASE_URL"]
        }
    }
}

/// How the user says the account signs in. Only a hint for the user's own
/// notes and for a later "does it match" check; Rafu never reads a credential.
public nonisolated enum AgentProfileSignInKind: String, Codable, CaseIterable, Sendable {
    case subscription
    case console
    case singleSignOn
    case gateway
    case chatGPT
    case chatGPTDeviceCode
    case apiKey
}

/// One named account of one agent CLI: a folder and a few switches. The value
/// holds no credential. Every field after `configDirectory` decodes with
/// `decodeIfPresent`, so a field added later never breaks a stored list.
public nonisolated struct AgentProfile: Codable, Hashable, Sendable, Identifiable {
    public var id: UUID
    public var kind: AgentProfileKind
    public var name: String
    /// An absolute, normalised folder path (see `AgentProfileValidation`). The
    /// text is also the Keychain key of Claude Code, so Rafu never rewrites it.
    public var configDirectory: String
    public var cleansProviderVariables: Bool
    public var expectedSignIn: AgentProfileSignInKind?
    /// `true` when Rafu made the folder, so a later remove may offer to delete
    /// it. Rafu never deletes a folder it did not make.
    public var createdByRafu: Bool
    /// The icon the user picked, or `nil` for the default mark. A caller
    /// stores only an icon that the app catalogue validated.
    public var icon: AgentProfileIcon?

    public init(
        id: UUID = UUID(),
        kind: AgentProfileKind,
        name: String,
        configDirectory: String,
        cleansProviderVariables: Bool = true,
        expectedSignIn: AgentProfileSignInKind? = nil,
        createdByRafu: Bool = false,
        icon: AgentProfileIcon? = nil
    ) {
        self.id = id
        self.kind = kind
        self.name = name
        self.configDirectory = configDirectory
        self.cleansProviderVariables = cleansProviderVariables
        self.expectedSignIn = expectedSignIn
        self.createdByRafu = createdByRafu
        self.icon = icon
    }

    private enum CodingKeys: String, CodingKey {
        case id, kind, name, configDirectory, cleansProviderVariables, expectedSignIn,
            createdByRafu, icon
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(UUID.self, forKey: .id)
        kind = try container.decode(AgentProfileKind.self, forKey: .kind)
        name = try container.decode(String.self, forKey: .name)
        configDirectory = try container.decode(String.self, forKey: .configDirectory)
        cleansProviderVariables =
            try container.decodeIfPresent(Bool.self, forKey: .cleansProviderVariables) ?? true
        expectedSignIn = try container.decodeIfPresent(
            AgentProfileSignInKind.self, forKey: .expectedSignIn)
        createdByRafu = try container.decodeIfPresent(Bool.self, forKey: .createdByRafu) ?? false
        icon = try container.decodeIfPresent(AgentProfileIcon.self, forKey: .icon)
    }
}

/// Pure checks of a profile name and a profile folder. Nothing here touches
/// the disk: the "is a folder" test comes in as a closure.
public nonisolated enum AgentProfileValidation {
    public static let maximumNameLength = 40
    public static let maximumFolderBytes = 1_024

    public enum Problem: Error, Equatable, Sendable {
        case nameEmpty
        case nameTooLong
        case nameNotOneLine
        case nameInUse
        case folderNotAbsolute
        case folderHasControlCharacter
        case folderTooLong
        case folderIsRoot
        case folderIsHome
        case folderIsDefaultAccount
        case folderNotFound
        case folderInWorkspace
        case folderInUse
        case limitReached
        case profileNotFound
    }

    /// The trimmed name, when it is valid: 1 to 40 characters, one line, no
    /// control character, and not used by another profile of the same kind
    /// (case does not count). `excluding` is the profile being renamed.
    public static func name(
        _ text: String, kind: AgentProfileKind, existing: [AgentProfile], excluding: UUID?
    ) -> Result<String, Problem> {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return .failure(.nameEmpty) }
        guard !trimmed.unicodeScalars.contains(where: isLineOrControl) else {
            return .failure(.nameNotOneLine)
        }
        guard trimmed.count <= maximumNameLength else { return .failure(.nameTooLong) }
        let taken = existing.contains {
            $0.kind == kind && $0.id != excluding
                && $0.name.caseInsensitiveCompare(trimmed) == .orderedSame
        }
        return taken ? .failure(.nameInUse) : .success(trimmed)
    }

    /// The folder text in its stored form. It expands a leading `~/` once and
    /// removes end slashes. It resolves no link and changes nothing else,
    /// because the exact text is the Keychain key of Claude Code.
    public static func normalizedFolder(_ text: String, home: String) -> Result<String, Problem> {
        guard !text.unicodeScalars.contains(where: isLineOrControl) else {
            return .failure(.folderHasControlCharacter)
        }
        let homePath = strippingEndSlashes(home)
        var path = text
        if path == "~" {
            path = homePath
        } else if path.hasPrefix("~/") {
            path = homePath + "/" + path.dropFirst(2)
        }
        guard path.hasPrefix("/") else { return .failure(.folderNotAbsolute) }
        path = strippingEndSlashes(path)
        guard path.utf8.count <= maximumFolderBytes else { return .failure(.folderTooLong) }
        guard !path.isEmpty else { return .failure(.folderIsRoot) }
        guard path != homePath else { return .failure(.folderIsHome) }
        let defaults = AgentProfileKind.allCases.map { homePath + "/" + $0.defaultFolderName }
        guard !defaults.contains(path) else { return .failure(.folderIsDefaultAccount) }
        return .success(path)
    }

    /// The folder in its stored form, when it also exists as a folder, is not
    /// inside a workspace root, and no other profile of the kind uses it.
    public static func folder(
        _ text: String,
        kind: AgentProfileKind,
        home: String,
        workspaceRoots: [String],
        existing: [AgentProfile],
        excluding: UUID?,
        isDirectory: (String) -> Bool
    ) -> Result<String, Problem> {
        let path: String
        switch normalizedFolder(text, home: home) {
        case .success(let value): path = value
        case .failure(let problem): return .failure(problem)
        }
        guard isDirectory(path) else { return .failure(.folderNotFound) }
        let components = pathComponents(path)
        let inWorkspace = workspaceRoots.contains { root in
            let rootComponents = pathComponents(root)
            return !rootComponents.isEmpty && components.starts(with: rootComponents)
        }
        guard !inWorkspace else { return .failure(.folderInWorkspace) }
        let used = existing.contains {
            $0.kind == kind && $0.id != excluding && $0.configDirectory == path
        }
        return used ? .failure(.folderInUse) : .success(path)
    }

    private static func isLineOrControl(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar.properties.generalCategory {
        case .control, .lineSeparator, .paragraphSeparator: true
        default: false
        }
    }

    private static func strippingEndSlashes(_ text: String) -> String {
        var result = Substring(text)
        while result.hasSuffix("/") { result = result.dropLast() }
        return String(result)
    }

    private static func pathComponents(_ path: String) -> [Substring] {
        path.split(separator: "/", omittingEmptySubsequences: true)
    }
}

/// Applies a profile to the environment of one agent.
public nonisolated enum AgentProfileEnvironment {
    /// Sets the one folder variable of the profile's kind. With
    /// `cleansProviderVariables` on, it also removes the fixed list of that
    /// kind. Nothing else changes, and the folder variable of the other kind
    /// is never touched.
    public static func apply(_ profile: AgentProfile, to environment: [String: String])
        -> [String: String]
    {
        var result = environment
        if profile.cleansProviderVariables {
            for name in profile.kind.removedVariables { result.removeValue(forKey: name) }
        }
        result[profile.kind.folderVariable] = profile.configDirectory
        return result
    }
}

/// Finds account folders the user already made next to the default one, such
/// as `.claude-work`, from the names of the entries in the home folder.
public nonisolated enum AgentProfileDiscovery {
    public struct Candidate: Equatable, Sendable {
        public let kind: AgentProfileKind
        public let folderName: String
        public let suggestedName: String
    }

    public static func candidates(homeEntryNames: [String]) -> [Candidate] {
        var result: [Candidate] = []
        for entry in homeEntryNames {
            for kind in AgentProfileKind.allCases {
                let prefix = kind.defaultFolderName + "-"
                guard entry.hasPrefix(prefix), entry.count > prefix.count else { continue }
                let suffix = String(entry.dropFirst(prefix.count))
                let suggested = suffix.prefix(1).uppercased() + suffix.dropFirst()
                result.append(Candidate(kind: kind, folderName: entry, suggestedName: suggested))
            }
        }
        return result.sorted { $0.folderName < $1.folderName }
    }
}

/// The folder name Rafu suggests for a new profile.
public nonisolated enum AgentProfileFolderName {
    /// `.claude-<slug>` or `.codex-<slug>`. The slug is the name in lower
    /// case, each run of other characters is one `-`, and the two ends have no
    /// `-`. An empty slug becomes `profile`.
    public static func suggested(kind: AgentProfileKind, name: String) -> String {
        var slug = ""
        var pendingSeparator = false
        for scalar in name.lowercased().unicodeScalars {
            let isAllowed =
                (scalar.value >= 0x61 && scalar.value <= 0x7A)
                || (scalar.value >= 0x30 && scalar.value <= 0x39)
            if isAllowed {
                if pendingSeparator && !slug.isEmpty { slug.append("-") }
                pendingSeparator = false
                slug.unicodeScalars.append(scalar)
            } else {
                pendingSeparator = true
            }
        }
        return kind.defaultFolderName + "-" + (slug.isEmpty ? "profile" : slug)
    }
}
