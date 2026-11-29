import Foundation
import RafuCore
import RafuWidgetShared
import Testing

@testable import RafuApp

// Synthetic values and temporary folders only: no test here reads `~`, the
// network, or a Keychain. Fixture transcript lines hold numbers and dates.

private let now = Date(timeIntervalSince1970: 1_784_800_800)

private func window(_ label: String, percent: Double?, tokens: Int? = nil) -> UsageWindow {
    UsageWindow(label: label, percent: percent, tokens: tokens, resetsAt: nil)
}

private func snapshot(_ windows: [UsageWindow]) -> UsageSnapshot {
    UsageSnapshot(providerID: .codex, windows: windows, costLine: nil, identity: nil)
}

private func share(_ percent: Double, tokens: Int = 184_000) -> SessionTokenShare.Share {
    .init(percent: percent, sessionTokens: tokens, accountTokens: 600_000)
}

// MARK: Value

@Suite("Terminal title usage value")
struct TerminalTitleUsageValueTests {
    @Test func bothPercentsGiveTwoAccountRings() {
        let value = TerminalTitleUsageValue.make(
            accountName: "Personal",
            snapshot: snapshot([window("5h", percent: 42), window("7d", percent: 9)]),
            share: nil)
        #expect(value.fiveHourUsedPercent == 42)
        #expect(value.weeklyUsedPercent == 9)
        #expect(value.hasAccountRings)
        #expect(!value.hasTerminalRing)
    }

    @Test func onePercentGivesOneRing() {
        let value = TerminalTitleUsageValue.make(
            accountName: nil, snapshot: snapshot([window("5h", percent: 42)]), share: nil)
        #expect(value.fiveHourUsedPercent == 42)
        #expect(value.weeklyUsedPercent == nil)
        #expect(value.hasAccountRings)
    }

    @Test func noPercentGivesNoAccountRing() {
        // A Claude Code account that is not connected has token totals only.
        let tokensOnly = snapshot([
            window("5h", percent: nil, tokens: 1_000), window("7d", percent: nil, tokens: 9_000),
        ])
        let value = TerminalTitleUsageValue.make(
            accountName: "Work", snapshot: tokensOnly, share: nil)
        #expect(!value.hasAccountRings)
        #expect(value.isEmpty)
        #expect(TerminalTitleUsageValue.make(accountName: nil, snapshot: nil, share: nil).isEmpty)
    }

    @Test func otherWindowsAreNotTheAccountRings() {
        let value = TerminalTitleUsageValue.make(
            accountName: nil, snapshot: snapshot([window("Opus 7d", percent: 70)]), share: nil)
        #expect(!value.hasAccountRings)
    }

    @Test func aShareAloneGivesOnlyTheTerminalRing() {
        let value = TerminalTitleUsageValue.make(
            accountName: nil, snapshot: nil, share: share(31))
        #expect(value.hasTerminalRing)
        #expect(!value.hasAccountRings)
        #expect(value.terminalSharePercent == 31)
    }

    @Test func shareLineSaysAboutAndOnThisMac() {
        let named = TerminalTitleUsageValue.shareLine(share: share(31), accountName: "Personal")
        #expect(
            named
                == "This terminal: about 31% of Personal\u{2019}s tokens in this 5-hour window (184K tokens, on this Mac)."
        )
        let unnamed = TerminalTitleUsageValue.shareLine(
            share: share(0.4, tokens: 12), accountName: nil)
        #expect(unnamed.contains("about 0%"))
        #expect(unnamed.contains("this account\u{2019}s tokens"))
        #expect(unnamed.contains("on this Mac"))
    }
}

// MARK: Width order

@Suite("Header mark plan")
struct CanvasHeaderMarkPlanTests {
    private func plan(_ width: Double, returns: Bool = false, on: Bool = true)
        -> CanvasHeaderMarkPlan
    {
        CanvasHeaderMarkPlan.resolve(
            cardWidth: width, scale: 1, showsReturnToBoard: returns, ringsOn: on)
    }

    @Test func orderWithoutReturnToBoard() {
        // Percent text, then the rings, then the badge, then the elapsed time.
        #expect(plan(500).rings == .ringsAndText)
        #expect(plan(440).rings == .ringsAndText)
        #expect(plan(439).rings == .rings)
        #expect(plan(380).rings == .rings)
        #expect(plan(379).rings == .hidden)
        #expect(plan(379).badge == .markOnly)
        #expect(plan(320).rings == .hidden)
        #expect(plan(320).badge == .markOnly)
        #expect(plan(320).showsElapsed)
        #expect(plan(279).badge == .hidden)
        #expect(plan(279).showsElapsed)
        #expect(!plan(259).showsElapsed)
    }

    @Test func orderWithReturnToBoard() {
        for width in [320.0, 379, 380, 439, 440, 499] {
            #expect(plan(width, returns: true).rings == .hidden)
        }
        #expect(plan(500, returns: true).rings == .ringsAndText)
        // The badge holds while the rings are gone.
        #expect(plan(499, returns: true).badge == .full)
    }

    @Test func switchOffHidesTheRingsAtEveryWidth() {
        for width in [320.0, 379, 380, 439, 440, 499, 500, 900] {
            #expect(plan(width, on: false).rings == .hidden)
        }
    }

    @Test func theBadgeAndElapsedRulesKeepTheirOldWidths() {
        for (width, scale) in [(640.0, 1.0), (640, 0.5), (640, 0.3), (300, 1)] {
            let result = CanvasHeaderMarkPlan.resolve(
                cardWidth: width, scale: scale, showsReturnToBoard: false, ringsOn: true)
            #expect(result.badge == CanvasAgentProfileBadge.fit(cardWidth: width, scale: scale))
        }
    }
}

// MARK: Reader

@Suite("Terminal share reader")
struct TerminalShareReaderTests {
    private func makeFolder() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appending(
            path: "rafu-share-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    private func iso(_ date: Date) -> String {
        date.formatted(Date.ISO8601FormatStyle(includingFractionalSeconds: true))
    }

    private func claudeLine(at date: Date, tokens: Int) -> String {
        #"{"timestamp":"\#(iso(date))","message":{"usage":{"input_tokens":\#(tokens),"output_tokens":0}}}"#
    }

    private func codexLine(at date: Date, tokens: Int) -> String {
        #"{"timestamp":"\#(iso(date))","type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"total_tokens":\#(tokens)}}}}"#
    }

    private func write(_ lines: [String], to url: URL, modified: Date = now) throws {
        try FileManager.default.createDirectory(
            at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try lines.joined(separator: "\n").write(to: url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.modificationDate: modified], ofItemAtPath: url.path)
    }

    @Test func claudeShareFromTwoSessionsInTheWindow() async throws {
        let root = try makeFolder()
        defer { try? FileManager.default.removeItem(at: root) }
        let projects = root.appending(path: "projects/app", directoryHint: .isDirectory)
        let inWindow = now.addingTimeInterval(-600)
        // Session A: 300 in the window, 900 five hours and one minute ago.
        try write(
            [
                claudeLine(at: inWindow, tokens: 300),
                claudeLine(at: now.addingTimeInterval(-5 * 3_600 - 60), tokens: 900),
            ], to: projects.appending(path: "AAAA-1.jsonl"))
        // Session B: 700 in the window.
        try write(
            [claudeLine(at: inWindow, tokens: 700)], to: projects.appending(path: "bbbb-2.jsonl"))
        // Session C: an old file, outside the window by its change time.
        try write(
            [claudeLine(at: inWindow, tokens: 5_000)], to: projects.appending(path: "cccc-3.jsonl"),
            modified: now.addingTimeInterval(-6 * 3_600))
        let cardA = CanvasCardID()
        let cardB = CanvasCardID()
        let group = TerminalShareGroup(
            kind: .claude, root: root, sessions: [cardA: "aaaa-1", cardB: "BBBB-2"], now: now)
        let shares = await TerminalShareReader.shares(for: group)
        #expect(shares[cardA]?.percent == 30)
        #expect(shares[cardA]?.sessionTokens == 300)
        #expect(shares[cardA]?.accountTokens == 1_000)
        #expect(shares[cardB]?.percent == 70)
    }

    @Test func codexSessionIDIsTheIDAtTheEndOfTheRolloutName() async throws {
        let root = try makeFolder()
        defer { try? FileManager.default.removeItem(at: root) }
        let thread = UUID().uuidString.lowercased()
        let other = UUID().uuidString.lowercased()
        let sessions = root.appending(path: "sessions/2026/11/29", directoryHint: .isDirectory)
        let inWindow = now.addingTimeInterval(-60)
        try write(
            [codexLine(at: inWindow, tokens: 250), "not json"],
            to: sessions.appending(path: "rollout-2026-11-29T10-00-00-\(thread).jsonl"))
        try write(
            [codexLine(at: inWindow, tokens: 750)],
            to: sessions.appending(path: "rollout-2026-11-29T10-05-00-\(other).jsonl"))
        let card = CanvasCardID()
        let group = TerminalShareGroup(
            kind: .codex, root: root, sessions: [card: thread.uppercased()], now: now)
        let shares = await TerminalShareReader.shares(for: group)
        #expect(shares[card]?.percent == 25)
    }

    @Test func noTokensInTheWindowGivesNoShare() async throws {
        let root = try makeFolder()
        defer { try? FileManager.default.removeItem(at: root) }
        let card = CanvasCardID()
        let group = TerminalShareGroup(
            kind: .claude, root: root, sessions: [card: "x"], now: now)
        #expect(await TerminalShareReader.shares(for: group).isEmpty)
    }

    @Test func readsOnlyBelowTheAccountFolder() async throws {
        let root = try makeFolder()
        let outside = try makeFolder()
        defer {
            try? FileManager.default.removeItem(at: root)
            try? FileManager.default.removeItem(at: outside)
        }
        let line = claudeLine(at: now.addingTimeInterval(-60), tokens: 100)
        // A transcript next to the account folder, not below it.
        try write([line], to: outside.appending(path: "projects/app/s1.jsonl"))
        // A transcript in the account folder, but not below `projects`.
        try write([line], to: root.appending(path: "other/s1.jsonl"))
        #expect(
            TerminalShareReader.samples(
                kind: .claude, root: root, windowStart: now.addingTimeInterval(-18_000)
            ).isEmpty)
        // `projects` is a link to the folder outside: refused.
        try FileManager.default.createSymbolicLink(
            at: root.appending(path: "projects"),
            withDestinationURL: outside.appending(path: "projects"))
        #expect(
            TerminalShareReader.samples(
                kind: .claude, root: root, windowStart: now.addingTimeInterval(-18_000)
            ).isEmpty)
    }

    @Test func profileFolderMustBeAbsolute() {
        #expect(TerminalShareReader.root(forProfileFolder: "relative/path") == nil)
        #expect(TerminalShareReader.root(forProfileFolder: "~/x") == nil)
        #expect(TerminalShareReader.root(forProfileFolder: "/tmp/x")?.path == "/tmp/x")
        #expect(
            TerminalShareReader.defaultRoot(
                for: .codex, home: URL(fileURLWithPath: "/Users/test", isDirectory: true)
            ).path == "/Users/test/.codex")
    }

    @Test func sessionIDFromFileName() {
        #expect(TerminalShareReader.sessionID(ofFileNamed: "ABC-123.jsonl") == "abc-123")
        let id = "0198A1B2-C3D4-7E5F-8A9B-0C1D2E3F4A5B"
        #expect(
            TerminalShareReader.sessionID(ofFileNamed: "rollout-2026-11-29T10-00-00-\(id).jsonl")
                == id.lowercased())
        #expect(
            TerminalShareReader.sessionID(ofFileNamed: "rollout-short.jsonl") == "rollout-short")
    }
}

// MARK: Store

/// Lets a test hold a read and release it, with no sleep.
private actor ReadGate {
    private var calls: [TerminalShareGroup] = []
    private var waiting: [CheckedContinuation<Void, Never>] = []
    private var started: [CheckedContinuation<Void, Never>] = []

    var recorded: [TerminalShareGroup] { calls }

    func read(_ group: TerminalShareGroup) async -> [CanvasCardID: SessionTokenShare.Share] {
        calls.append(group)
        let waiters = started
        started = []
        for waiter in waiters { waiter.resume() }
        await withCheckedContinuation { waiting.append($0) }
        var result: [CanvasCardID: SessionTokenShare.Share] = [:]
        for (card, session) in group.sessions {
            result[card] = share(Double(session.count))
        }
        return result
    }

    func untilCalls(_ count: Int) async {
        while calls.count < count {
            await withCheckedContinuation { started.append($0) }
        }
    }

    func releaseOne() {
        guard !waiting.isEmpty else { return }
        waiting.removeFirst().resume()
    }
}

@MainActor
@Suite("Terminal title usage store")
struct TerminalTitleUsageStoreTests {
    private let root = URL(fileURLWithPath: "/tmp/rafu-store-test", isDirectory: true)

    private func request(_ session: String, kind: AgentProfileKind = .claude, root: URL? = nil)
        -> TerminalTitleUsageStore.Request
    {
        .init(kind: kind, root: root ?? self.root, sessionID: session)
    }

    private func store(
        gate: ReadGate, surface: @escaping @MainActor (Bool) -> Void = { _ in }
    ) -> TerminalTitleUsageStore {
        TerminalTitleUsageStore(
            reader: { await gate.read($0) }, now: { now }, surfaceChanged: surface)
    }

    @Test func aReadGivesTheShareOfItsCard() async {
        let gate = ReadGate()
        let store = store(gate: gate)
        let card = CanvasCardID()
        store.request(request("abc"), card: card)
        await gate.untilCalls(1)
        await gate.releaseOne()
        await store.settle()
        #expect(store.shares[card]?.percent == 3)
    }

    @Test func aNewerRequestReplacesAWaitingRead() async {
        let gate = ReadGate()
        let store = store(gate: gate)
        let card = CanvasCardID()
        store.request(request("first"), card: card)
        await gate.untilCalls(1)
        // While the first read runs, two newer turn ends arrive. Only the
        // last one is read.
        store.request(request("second"), card: card)
        store.request(request("third!"), card: card)
        await gate.releaseOne()
        await gate.untilCalls(2)
        await gate.releaseOne()
        await store.settle()
        let calls = await gate.recorded
        #expect(calls.map(\.sessions[card]) == ["first", "third!"])
        #expect(store.shares[card]?.percent == 6)
    }

    @Test func oneReadServesEveryCardOfTheSameAccount() async {
        let gate = ReadGate()
        let store = store(gate: gate)
        let a = CanvasCardID()
        let b = CanvasCardID()
        let c = CanvasCardID()
        store.request(request("aa"), card: a)
        await gate.untilCalls(1)
        // b and c wait behind a's read; they share one read.
        store.request(request("bbb"), card: b)
        store.request(request("cccc"), card: c)
        await gate.releaseOne()
        await gate.untilCalls(2)
        await gate.releaseOne()
        await store.settle()
        let calls = await gate.recorded
        #expect(calls.count == 2)
        #expect(Set(calls[1].sessions.keys) == [b, c])
        #expect(store.shares[a]?.percent == 2)
        #expect(store.shares[b]?.percent == 3)
        #expect(store.shares[c]?.percent == 4)
    }

    @Test func anotherAccountReadsAfterTheFirst() async {
        let gate = ReadGate()
        let store = store(gate: gate)
        let a = CanvasCardID()
        let b = CanvasCardID()
        store.request(request("aa"), card: a)
        store.request(request("bbb", kind: .codex), card: b)
        await gate.untilCalls(1)
        #expect(await gate.recorded.count == 1)
        await gate.releaseOne()
        await gate.untilCalls(2)
        await gate.releaseOne()
        await store.settle()
        let calls = await gate.recorded
        #expect(calls.map(\.kind) == [.claude, .codex])
    }

    @Test func removingTheCardCancelsItsReadAndDropsItsShare() async {
        let gate = ReadGate()
        let store = store(gate: gate)
        let card = CanvasCardID()
        let other = CanvasCardID()
        store.request(request("abc"), card: card)
        await gate.untilCalls(1)
        store.request(request("later"), card: other)
        store.forget(card: card)
        // The read of `card` is cancelled; the next one starts at once.
        await gate.untilCalls(2)
        await gate.releaseOne()
        await gate.releaseOne()
        await store.settle()
        #expect(store.shares[card] == nil)
        #expect(store.shares[other]?.percent == 5)
    }

    @Test func noRequestMeansNoShare() async {
        let gate = ReadGate()
        let store = store(gate: gate)
        let card = CanvasCardID()
        store.request(request("abc"), card: card)
        await gate.untilCalls(1)
        await gate.releaseOne()
        await store.settle()
        #expect(store.shares[card] != nil)
        store.request(nil, card: card)
        #expect(store.shares[card] == nil)
    }

    @Test func surfaceChangesOnlyAtTheFirstAndTheLastMark() {
        let gate = ReadGate()
        var changes: [Bool] = []
        let store = store(gate: gate) { changes.append($0) }
        let a = CanvasCardID()
        let b = CanvasCardID()
        #expect(!store.hasRingBoard)
        store.setDrawn(true, card: a)
        store.setDrawn(true, card: a)
        store.setDrawn(true, card: b)
        #expect(store.hasRingBoard)
        store.setDrawn(false, card: a)
        #expect(store.hasRingBoard)
        store.setDrawn(false, card: b)
        store.setDrawn(false, card: b)
        #expect(!store.hasRingBoard)
        #expect(changes == [true, false])
    }

    @Test func thePopoverOpensOnlyWhereTheHeaderCanShowIt() {
        let store = store(gate: ReadGate())
        let card = CanvasCardID()
        store.show(card)
        #expect(store.presentedCard == nil)
        store.setAnchored(true, card: card)
        #expect(store.canShow(card))
        store.show(card)
        #expect(store.presentedCard == card)
        // The header goes away while the popover is open: the board gets its
        // keys back.
        store.setAnchored(false, card: card)
        #expect(store.presentedCard == nil)
        #expect(!store.canShow(card))
    }
}
