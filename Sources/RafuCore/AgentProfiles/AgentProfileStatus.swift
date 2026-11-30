import Foundation

/// What a status check says about one profile. The type has no field that can
/// hold an organisation id, a token or the raw text of the CLI: the parsers
/// read named keys only and keep a state, an optional word and an optional
/// email.
public nonisolated struct AgentProfileStatus: Equatable, Sendable {
    public enum State: String, Equatable, Sendable {
        case signedIn
        case signedOut
        case expired
        case folderMissing
        case folderNotConfirmed
        case notInstalled
        case couldNotCheck
    }

    public let state: State
    /// A short word for a known sign-in kind ("Subscription", "ChatGPT").
    public let kindWord: String?
    /// Only when the check asked for it.
    public let email: String?

    public init(state: State, kindWord: String? = nil, email: String? = nil) {
        self.state = state
        self.kindWord = kindWord
        self.email = email
    }
}

extension AgentProfileStatus {
    public static let maximumEmailLength = 254

    /// Reads the output of `claude auth status --json`. Exit code 0 means
    /// signed in and 1 means signed out; any other code, or output that is not
    /// the expected JSON, is `couldNotCheck`.
    public static func claude(
        output: Data,
        exitCode: Int32,
        expectedFolder: String?,
        includesEmail: Bool,
        now: Date = Date()
    ) -> AgentProfileStatus {
        guard exitCode == 0 || exitCode == 1,
            let raw = try? JSONDecoder().decode(ClaudeStatusJSON.self, from: output),
            let loggedIn = raw.loggedIn
        else { return AgentProfileStatus(state: .couldNotCheck) }
        guard loggedIn else { return AgentProfileStatus(state: .signedOut) }

        if let expectedFolder {
            let reported = raw.configDirectory.map(strippingEndSlashes)
            if reported != strippingEndSlashes(expectedFolder) {
                return AgentProfileStatus(state: .folderNotConfirmed)
            }
        }

        var kindWord: String?
        // Claude Code 2.1.332 reports a subscription sign-in (personal and
        // enterprise) as "claude.ai" and a Console sign-in as "api_key"
        // (verified 2026-11-30). "oauth" is kept for older versions.
        if let method = raw.authMethod, ["claude.ai", "oauth"].contains(method),
            raw.apiProvider == "firstParty",
            let plan = raw.subscriptionType, !plan.isEmpty
        {
            kindWord = "Subscription"
        }
        let email = includesEmail ? raw.email.flatMap(singleLineEmail) : nil
        let isExpired = raw.loginExpiresAt.flatMap(parseDate).map { $0 < now } ?? false
        return AgentProfileStatus(
            state: isExpired ? .expired : .signedIn, kindWord: kindWord, email: email)
    }

    /// Reads the output of `codex login status`. It has no JSON form.
    public static func codex(output: Data, exitCode: Int32) -> AgentProfileStatus {
        let lines = String(decoding: output, as: UTF8.self)
            .split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        switch exitCode {
        case 0:
            let word = lines.first == "Logged in using ChatGPT" ? "ChatGPT" : nil
            return AgentProfileStatus(state: .signedIn, kindWord: word)
        case 1 where lines.contains("Not logged in"):
            return AgentProfileStatus(state: .signedOut)
        default:
            return AgentProfileStatus(state: .couldNotCheck)
        }
    }

    private static func strippingEndSlashes(_ text: String) -> String {
        var result = Substring(text)
        while result.hasSuffix("/") { result = result.dropLast() }
        return String(result)
    }

    private static func singleLineEmail(_ text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.count <= maximumEmailLength,
            !trimmed.unicodeScalars.contains(where: {
                switch $0.properties.generalCategory {
                case .control, .lineSeparator, .paragraphSeparator: true
                default: false
                }
            })
        else { return nil }
        return trimmed
    }

    /// The format of `loginExpiresAt` is not verified. A value that does not
    /// parse as ISO 8601 is ignored.
    private static func parseDate(_ text: String) -> Date? {
        let plain = ISO8601DateFormatter()
        plain.formatOptions = [.withInternetDateTime]
        if let date = plain.date(from: text) { return date }
        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return fractional.date(from: text)
    }
}

/// The named keys the parser reads. `orgId`, `orgName`, tokens and every other
/// key are ignored by the decoder. A key of an unexpected type is treated as
/// absent, so one odd value does not hide the rest.
private nonisolated struct ClaudeStatusJSON: Decodable {
    let loggedIn: Bool?
    let authMethod: String?
    let apiProvider: String?
    let subscriptionType: String?
    let email: String?
    let configDirectory: String?
    let loginExpiresAt: String?

    private enum CodingKeys: String, CodingKey {
        case loggedIn, authMethod, apiProvider, subscriptionType, email, configDirectory,
            loginExpiresAt
    }

    init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        loggedIn = try? container.decodeIfPresent(Bool.self, forKey: .loggedIn)
        authMethod = try? container.decodeIfPresent(String.self, forKey: .authMethod)
        apiProvider = try? container.decodeIfPresent(String.self, forKey: .apiProvider)
        subscriptionType = try? container.decodeIfPresent(String.self, forKey: .subscriptionType)
        email = try? container.decodeIfPresent(String.self, forKey: .email)
        configDirectory = try? container.decodeIfPresent(String.self, forKey: .configDirectory)
        loginExpiresAt = try? container.decodeIfPresent(String.self, forKey: .loginExpiresAt)
    }
}
