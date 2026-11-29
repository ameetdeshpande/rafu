import Foundation

/// One Antigravity (`agy`) terminal status report, OSC 7501:
/// `ESC ] 7501 ; state=<state>[:kind=<kind>]:app=antigravity[:msg=<base64>] BEL`.
///
/// Pure and bounded. The `msg` of a `done` report is the agent's final answer
/// text: it is never decoded, kept, or logged. A `msg` is decoded only for a
/// `blocked` report that is not the sign-in check (`kind=auth`, which `agy`
/// sends once at each start, also when signed in), from at most
/// `maximumEncodedMessageLength` base64 characters, and then cleaned like
/// request text (`CanvasAgentRequest.clean`).
public struct AntigravityTerminalStatus: Equatable, Sendable {
    /// The environment key that makes `agy` send OSC 7501 to a terminal that
    /// does not answer its support check.
    public static let environmentKey = "AGY_CLI_OSC7501"
    /// The value that turns the report on.
    public static let environmentValue = "on"
    /// The most payload bytes looked at.
    public static let maximumPayloadBytes = 65_536
    /// The longest base64 `msg` decoded.
    public static let maximumEncodedMessageLength = 2_048

    public enum State: String, Equatable, Sendable {
        case working
        case idle
        case done
        case blocked
    }

    public enum Kind: Equatable, Sendable {
        /// A tool permission question ("Approve Bash: date > b.txt").
        case permission
        /// The sign-in check. Stored, but never raises attention.
        case auth
        /// Any other or no kind.
        case other(String?)
    }

    public let state: State
    /// Set for `blocked` only.
    public let kind: Kind?
    /// The cleaned message of a `blocked` report that is not `auth`; `nil`
    /// otherwise. Kept in memory only, never logged.
    public let message: String?
    /// `false` when the message was cut or changed by cleaning, or was too
    /// long to decode.
    public let messageIsExact: Bool

    public init(
        state: State, kind: Kind? = nil, message: String? = nil, messageIsExact: Bool = true
    ) {
        self.state = state
        self.kind = state == .blocked ? (kind ?? .other(nil)) : nil
        self.message = message
        self.messageIsExact = messageIsExact
    }

    /// A permission question: `blocked` with `kind=permission`.
    public var isPermission: Bool { state == .blocked && kind == .permission }

    /// A report that asks for the person: `blocked` that is not the sign-in
    /// check.
    public var needsPerson: Bool {
        guard state == .blocked else { return false }
        return kind != .auth
    }

    /// Parses the text after `7501;`. `nil` for anything that is not an
    /// Antigravity status with a known state.
    public static func parse(_ payload: some Collection<UInt8>) -> AntigravityTerminalStatus? {
        let bounded = payload.prefix(maximumPayloadBytes)
        let text = String(decoding: bounded, as: UTF8.self)
        var fields: [String: Substring] = [:]
        for field in text.split(separator: ":", omittingEmptySubsequences: true) {
            guard let equals = field.firstIndex(of: "=") else { continue }
            let key = String(field[field.startIndex..<equals])
            guard fields[key] == nil else { continue }
            fields[key] = field[field.index(after: equals)...]
        }
        guard fields["app"] == "antigravity",
            let rawState = fields["state"], let state = State(rawValue: String(rawState))
        else { return nil }
        guard state == .blocked else { return AntigravityTerminalStatus(state: state) }
        let kind: Kind =
            switch fields["kind"].map(String.init) {
            case "permission": .permission
            case "auth": .auth
            case let other: .other(other.map { String($0.prefix(64)) })
            }
        guard kind != .auth, let encoded = fields["msg"] else {
            return AntigravityTerminalStatus(state: state, kind: kind)
        }
        guard encoded.count <= maximumEncodedMessageLength else {
            return AntigravityTerminalStatus(state: state, kind: kind, messageIsExact: false)
        }
        guard let data = Data(base64Encoded: String(encoded)),
            let decoded = String(data: data, encoding: .utf8)
        else {
            return AntigravityTerminalStatus(state: state, kind: kind, messageIsExact: false)
        }
        let cleaned = CanvasAgentRequest.clean(
            decoded, limit: CanvasAgentRequest.Limits.noticeBytes, keepsLineBreaks: false)
        return AntigravityTerminalStatus(
            state: state, kind: kind, message: cleaned.text.isEmpty ? nil : cleaned.text,
            messageIsExact: !cleaned.altered)
    }
}
