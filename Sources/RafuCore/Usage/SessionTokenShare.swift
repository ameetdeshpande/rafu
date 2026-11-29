import Foundation

/// The part of an account's tokens, in one time window, that one agent
/// session made. It is an ESTIMATE: it counts only the transcripts and
/// rollouts on this Mac, another device is not counted, and a provider can
/// weigh cached tokens in another way. A caller must say "about" and
/// "estimate" next to the number.
///
/// This type is pure. It reads no file, starts no process, and keeps no
/// text: a `Sample` holds a session id, a date, and a token count. The two
/// line decoders read only the named number and date keys.
///
/// Verified key names (2026-11-29, key names only):
/// - Claude Code transcript line of an answer: top-level `timestamp`, and
///   `message.usage` with `input_tokens`, `output_tokens`,
///   `cache_creation_input_tokens`, `cache_read_input_tokens`.
/// - Codex rollout line: `type == "event_msg"`, `payload.type ==
///   "token_count"`, `payload.info.last_token_usage.total_tokens` (this turn),
///   top-level `timestamp`.
///
/// Claude Code can write more than one line for one answer (UNVERIFIED).
/// The share is a ratio of two sums made in the same way, so such a repeat
/// moves it little. No de-duplication rule exists until a real file shows one.
public nonisolated enum SessionTokenShare {
    /// One answer's tokens. Numbers and a date only; no text field.
    public struct Sample: Equatable, Sendable {
        public var sessionID: String
        public var timestamp: Date
        public var tokens: Int

        public init(sessionID: String, timestamp: Date, tokens: Int) {
            self.sessionID = sessionID
            self.timestamp = timestamp
            self.tokens = tokens
        }
    }

    public struct Share: Equatable, Sendable {
        /// `0...100`.
        public var percent: Double
        public var sessionTokens: Int
        public var accountTokens: Int

        public init(percent: Double, sessionTokens: Int, accountTokens: Int) {
            self.percent = percent
            self.sessionTokens = sessionTokens
            self.accountTokens = accountTokens
        }
    }

    /// The share of the account's tokens in `windowStart...now` that
    /// `sessionID` made. `nil` when the session is not known (`nil` or empty)
    /// or the account has no tokens in the window (no mark). A known session
    /// with no tokens in the window gives 0.
    public static func share(
        sessionID: String?, samples: [Sample], windowStart: Date, now: Date
    ) -> Share? {
        guard let sessionID, !sessionID.isEmpty else { return nil }
        var sessionTokens = 0
        var accountTokens = 0
        for sample in samples
        where sample.tokens > 0 && sample.timestamp >= windowStart && sample.timestamp <= now {
            accountTokens = saturatingAdd(accountTokens, sample.tokens)
            if sample.sessionID == sessionID {
                sessionTokens = saturatingAdd(sessionTokens, sample.tokens)
            }
        }
        guard accountTokens > 0 else { return nil }
        let raw = Double(sessionTokens) / Double(accountTokens) * 100
        return Share(
            percent: min(max(raw, 0), 100), sessionTokens: sessionTokens,
            accountTokens: accountTokens)
    }

    /// A Claude Code transcript line to a sample. The caller gives the
    /// session id (the transcript file name); the line's `sessionId` is not
    /// read. `nil` for a line with no usage, no timestamp, or bad JSON.
    public static func claudeSample(line: Data, sessionID: String) -> Sample? {
        guard let decoded = try? JSONDecoder().decode(ClaudeLine.self, from: line),
            let usage = decoded.message?.usage,
            let timestamp = decoded.timestamp.flatMap(parseTimestamp)
        else { return nil }
        let keys = [
            usage.inputTokens, usage.outputTokens, usage.cacheCreationInputTokens,
            usage.cacheReadInputTokens,
        ]
        var tokens = 0
        for value in keys { tokens = saturatingAdd(tokens, max(0, value ?? 0)) }
        return Sample(sessionID: sessionID, timestamp: timestamp, tokens: tokens)
    }

    /// A Codex rollout line to a sample: only an `event_msg` whose payload is
    /// `token_count` with `info`. `tokens` is this turn's `total_tokens`.
    public static func codexSample(line: Data, sessionID: String) -> Sample? {
        guard let decoded = try? JSONDecoder().decode(CodexLine.self, from: line),
            decoded.type == "event_msg", decoded.payload?.type == "token_count",
            let tokens = decoded.payload?.info?.lastTokenUsage?.totalTokens,
            let timestamp = decoded.timestamp.flatMap(parseTimestamp)
        else { return nil }
        return Sample(sessionID: sessionID, timestamp: timestamp, tokens: tokens)
    }

    /// ISO 8601 with or without fraction digits.
    static func parseTimestamp(_ text: String) -> Date? {
        if let date = try? Date.ISO8601FormatStyle(includingFractionalSeconds: true).parse(text) {
            return date
        }
        return try? Date.ISO8601FormatStyle().parse(text)
    }

    private static func saturatingAdd(_ lhs: Int, _ rhs: Int) -> Int {
        let (sum, overflow) = lhs.addingReportingOverflow(rhs)
        return overflow ? Int.max : sum
    }

    private struct ClaudeLine: Decodable {
        let timestamp: String?
        let message: Message?

        struct Message: Decodable {
            let usage: Usage?
        }

        struct Usage: Decodable {
            let inputTokens: Int?
            let outputTokens: Int?
            let cacheCreationInputTokens: Int?
            let cacheReadInputTokens: Int?

            enum CodingKeys: String, CodingKey {
                case inputTokens = "input_tokens"
                case outputTokens = "output_tokens"
                case cacheCreationInputTokens = "cache_creation_input_tokens"
                case cacheReadInputTokens = "cache_read_input_tokens"
            }
        }
    }

    private struct CodexLine: Decodable {
        let timestamp: String?
        let type: String?
        let payload: Payload?

        struct Payload: Decodable {
            let type: String?
            let info: Info?
        }

        struct Info: Decodable {
            let lastTokenUsage: Turn?

            enum CodingKeys: String, CodingKey {
                case lastTokenUsage = "last_token_usage"
            }
        }

        struct Turn: Decodable {
            let totalTokens: Int?

            enum CodingKeys: String, CodingKey {
                case totalTokens = "total_tokens"
            }
        }
    }
}
