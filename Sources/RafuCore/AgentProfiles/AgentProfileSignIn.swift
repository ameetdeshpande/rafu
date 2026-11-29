import Foundation

/// The sign-in and sign-out commands of each agent CLI, as argument arrays.
///
/// Pure: nothing here starts a process. Rafu starts only the CLI's own
/// commands, in a visible terminal, on a user action. The flags are the ones
/// seen in `claude auth login --help` and `codex login --help`.
public nonisolated enum AgentProfileSignIn {
    /// The sign-in kinds the create sheet offers for an agent, in order.
    public static func choices(for kind: AgentProfileKind) -> [AgentProfileSignInKind] {
        switch kind {
        case .claude: [.subscription, .console, .singleSignOn, .gateway]
        case .codex: [.chatGPT, .chatGPTDeviceCode, .apiKey]
        }
    }

    /// The words of a sign-in kind in the create sheet.
    public static func title(of signIn: AgentProfileSignInKind) -> String {
        switch signIn {
        case .subscription: "Claude subscription"
        case .console: "Anthropic Console (API billing)"
        case .singleSignOn: "Company single sign-on"
        case .gateway: "Company gateway"
        case .chatGPT: "ChatGPT"
        case .chatGPTDeviceCode: "ChatGPT with a device code"
        case .apiKey: "API key"
        }
    }

    /// The arguments after the executable for a sign-in, or `nil` when Rafu
    /// does not start that flow. `nil` for `signIn` means "no kind selected":
    /// the CLI's plain sign-in command.
    ///
    /// - A company gateway runs the plain CLI with no argument, so the user
    ///   sees what the CLI asks. How a gateway sign-in starts is not verified.
    /// - A Codex API key gives `nil`: Rafu has no field for a key and does
    ///   not start `codex login --with-api-key`. `apiKeyCommand` gives the
    ///   text for the user's own terminal.
    /// - A sign-in kind of the other agent gives `nil`.
    public static func loginArguments(
        kind: AgentProfileKind, signIn: AgentProfileSignInKind?
    ) -> [String]? {
        switch (kind, signIn) {
        case (.claude, nil): ["auth", "login"]
        case (.claude, .subscription?): ["auth", "login", "--claudeai"]
        case (.claude, .console?): ["auth", "login", "--console"]
        case (.claude, .singleSignOn?): ["auth", "login", "--sso"]
        case (.claude, .gateway?): []
        case (.codex, nil), (.codex, .chatGPT?): ["login"]
        case (.codex, .chatGPTDeviceCode?): ["login", "--device-auth"]
        case (.codex, .apiKey?): nil
        case (.claude, _), (.codex, _): nil
        }
    }

    /// The arguments after the executable for a sign-out.
    public static func logoutArguments(kind: AgentProfileKind) -> [String] {
        switch kind {
        case .claude: ["auth", "logout"]
        case .codex: ["logout"]
        }
    }

    /// The name of the CLI as a user types it.
    public static func commandName(of kind: AgentProfileKind) -> String {
        switch kind {
        case .claude: "claude"
        case .codex: "codex"
        }
    }

    /// "Rafu runs: claude auth login --claudeai with CLAUDE_CONFIG_DIR set to
    /// ~/.claude-personal". `folder` is `nil` for the default account, which
    /// sets no variable. The home folder shows as `~`.
    public static func commandWords(
        kind: AgentProfileKind, arguments: [String], folder: String?, home: String
    ) -> String {
        let command = ([commandName(of: kind)] + arguments).joined(separator: " ")
        guard let folder else { return "Rafu runs: \(command)" }
        return
            "Rafu runs: \(command) with \(kind.folderVariable) set to \(abbreviated(folder, home: home))"
    }

    /// The command a user runs in their own terminal to sign in to a Codex
    /// account profile with an API key. Rafu shows it and does not run it.
    public static func apiKeyCommand(folder: String?, home: String) -> String {
        let base = "codex login --with-api-key"
        guard let folder else { return base }
        return "\(AgentProfileKind.codex.folderVariable)=\(abbreviated(folder, home: home)) \(base)"
    }

    /// `path` with the home folder shown as `~`.
    public static func abbreviated(_ path: String, home: String) -> String {
        var homePath = Substring(home)
        while homePath.hasSuffix("/") { homePath = homePath.dropLast() }
        guard !homePath.isEmpty else { return path }
        if path == homePath { return "~" }
        if path.hasPrefix(homePath + "/") { return "~" + path.dropFirst(homePath.count) }
        return path
    }
}
