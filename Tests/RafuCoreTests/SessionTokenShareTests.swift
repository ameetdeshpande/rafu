import Foundation
import Testing

@testable import RafuCore

// The session token share. Fixture lines hold numbers and dates only: no real
// transcript text.

private let start = Date(timeIntervalSince1970: 1_784_800_800)
private let now = start.addingTimeInterval(5 * 3_600)

private func sample(_ session: String, _ tokens: Int, at offset: TimeInterval = 60)
    -> SessionTokenShare.Sample
{
    .init(sessionID: session, timestamp: start.addingTimeInterval(offset), tokens: tokens)
}

private func share(_ session: String?, _ samples: [SessionTokenShare.Sample])
    -> SessionTokenShare.Share?
{
    SessionTokenShare.share(sessionID: session, samples: samples, windowStart: start, now: now)
}

private func data(_ text: String) -> Data { Data(text.utf8) }

@Suite("Session token share")
struct SessionTokenShareTests {
    @Test func shareIsZeroMiddleAndAll() {
        #expect(share("a", [sample("b", 100)])?.percent == 0)
        let middle = share("a", [sample("a", 31), sample("b", 69)])
        #expect(middle?.percent == 31)
        #expect(middle?.sessionTokens == 31)
        #expect(middle?.accountTokens == 100)
        #expect(share("a", [sample("a", 40), sample("a", 60)])?.percent == 100)
    }

    @Test func nilWithoutSessionOrTokens() {
        #expect(share(nil, [sample("a", 10)]) == nil)
        #expect(share("", [sample("a", 10)]) == nil)
        #expect(share("a", []) == nil)
        #expect(share("a", [sample("a", 0)]) == nil)
    }

    @Test func knownSessionWithNoSampleInWindowIsZero() {
        let result = share("a", [sample("b", 50), sample("a", 10, at: -1)])
        #expect(result?.percent == 0)
        #expect(result?.sessionTokens == 0)
    }

    @Test func windowLimitsAreInclusive() {
        let samples = [
            sample("a", 10, at: -1),  // before the window
            sample("a", 20, at: 0),  // exactly at the start
            sample("b", 30, at: 5 * 3_600),  // exactly at now
            sample("b", 40, at: 5 * 3_600 + 1),  // after now
        ]
        let result = share("a", samples)
        #expect(result?.sessionTokens == 20)
        #expect(result?.accountTokens == 50)
    }

    @Test func negativeTokensAreIgnored() {
        let result = share("a", [sample("a", -500), sample("a", 10), sample("b", 30)])
        #expect(result?.sessionTokens == 10)
        #expect(result?.accountTokens == 40)
        #expect(result?.percent == 25)
    }

    @Test func sumPastIntMaxDoesNotTrap() throws {
        let result = try #require(
            share("a", [sample("a", Int.max), sample("b", Int.max), sample("a", 5)]))
        #expect(result.accountTokens == Int.max)
        #expect(result.sessionTokens == Int.max)
        #expect((0...100).contains(result.percent))
    }

    @Test func claudeLineWithAllFourKeys() throws {
        let line = data(
            #"{"timestamp":"2026-07-23T10:01:00.500Z","sessionId":"other","message":{"usage":{"input_tokens":1,"output_tokens":2,"cache_creation_input_tokens":3,"cache_read_input_tokens":4}}}"#
        )
        let result = try #require(SessionTokenShare.claudeSample(line: line, sessionID: "file"))
        #expect(result.tokens == 10)
        #expect(result.sessionID == "file")
        #expect(abs(result.timestamp.timeIntervalSince(start) - 60.5) < 0.001)
    }

    @Test func claudeLineWithOneKeyAbsent() throws {
        let line = data(
            #"{"timestamp":"2026-07-23T10:01:00Z","message":{"usage":{"input_tokens":5,"output_tokens":7}}}"#
        )
        let result = try #require(SessionTokenShare.claudeSample(line: line, sessionID: "s"))
        #expect(result.tokens == 12)
        #expect(result.timestamp == start.addingTimeInterval(60))
    }

    @Test func claudeLineWithoutUsageOrBadJSON() {
        let noUsage = data(#"{"timestamp":"2026-07-23T10:01:00Z","message":{"role":"user"}}"#)
        #expect(SessionTokenShare.claudeSample(line: noUsage, sessionID: "s") == nil)
        #expect(SessionTokenShare.claudeSample(line: data("not json {"), sessionID: "s") == nil)
        let noTime = data(#"{"message":{"usage":{"input_tokens":5}}}"#)
        #expect(SessionTokenShare.claudeSample(line: noTime, sessionID: "s") == nil)
    }

    @Test func codexTokenCountLine() throws {
        let line = data(
            #"{"timestamp":"2026-07-23T10:02:00.250Z","type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"total_tokens":123},"total_token_usage":{"total_tokens":9999}}}}"#
        )
        let result = try #require(SessionTokenShare.codexSample(line: line, sessionID: "id"))
        #expect(result.tokens == 123)
        #expect(result.sessionID == "id")
    }

    @Test func codexLineWithoutInfoOtherEventOrBadJSON() {
        let noInfo = data(
            #"{"timestamp":"2026-07-23T10:02:00Z","type":"event_msg","payload":{"type":"token_count","info":null}}"#
        )
        #expect(SessionTokenShare.codexSample(line: noInfo, sessionID: "id") == nil)
        let other = data(
            #"{"timestamp":"2026-07-23T10:02:00Z","type":"event_msg","payload":{"type":"agent_message"}}"#
        )
        #expect(SessionTokenShare.codexSample(line: other, sessionID: "id") == nil)
        let wrongType = data(
            #"{"timestamp":"2026-07-23T10:02:00Z","type":"response_item","payload":{"type":"token_count","info":{"last_token_usage":{"total_tokens":1}}}}"#
        )
        #expect(SessionTokenShare.codexSample(line: wrongType, sessionID: "id") == nil)
        #expect(SessionTokenShare.codexSample(line: data("{"), sessionID: "id") == nil)
    }
}
