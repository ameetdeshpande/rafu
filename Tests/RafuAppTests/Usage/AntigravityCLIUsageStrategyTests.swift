import Foundation
import Synchronization
import Testing

@testable import RafuApp

// No test here starts the real `agy`, and no test writes to the real
// temporary run folder: each test injects a fake runner, a fake locator and
// its own private folder.

/// A fake hidden process. `.finish` yields its output and ends; `.hang`
/// yields its output and runs until `terminate()`.
private final class FakeUsageHandle: MeetingAgentProcessHandle {
    enum Script: Sendable {
        case finish(Data, exit: Int32)
        case hang(Data)
    }

    private struct State {
        var termination: MeetingAgentTermination?
        var waiters: [CheckedContinuation<MeetingAgentTermination, Never>] = []
        var terminateCalls = 0
    }

    let output: AsyncStream<Data>
    private let continuation: AsyncStream<Data>.Continuation
    private let state = Mutex(State())

    init(_ script: Script) {
        (output, continuation) = AsyncStream<Data>.makeStream(bufferingPolicy: .unbounded)
        switch script {
        case .finish(let data, let exit):
            if !data.isEmpty { continuation.yield(data) }
            continuation.finish()
            resolve(.exited(exit))
        case .hang(let data):
            if !data.isEmpty { continuation.yield(data) }
        }
    }

    var terminateCalls: Int { state.withLock { $0.terminateCalls } }

    func terminate() {
        state.withLock { $0.terminateCalls += 1 }
        continuation.finish()
        resolve(.signalled(15))
    }

    private func resolve(_ termination: MeetingAgentTermination) {
        let waiters = state.withLock {
            state -> [CheckedContinuation<MeetingAgentTermination, Never>] in
            guard state.termination == nil else { return [] }
            state.termination = termination
            defer { state.waiters = [] }
            return state.waiters
        }
        for waiter in waiters { waiter.resume(returning: termination) }
    }

    func termination() async -> MeetingAgentTermination {
        await withCheckedContinuation { continuation in
            let done = state.withLock { state -> MeetingAgentTermination? in
                if let termination = state.termination { return termination }
                state.waiters.append(continuation)
                return nil
            }
            if let done { continuation.resume(returning: done) }
        }
    }
}

/// Records each spec and hands out scripted handles.
private final class FakeUsageRunner: MeetingAgentProcessRunning {
    private let scripts: Mutex<[FakeUsageHandle.Script]>
    private let recorded = Mutex<([MeetingAgentProcessSpec], [FakeUsageHandle])>(([], []))
    private let onStart: (@Sendable () -> Void)?

    init(_ scripts: [FakeUsageHandle.Script], onStart: (@Sendable () -> Void)? = nil) {
        self.scripts = Mutex(scripts)
        self.onStart = onStart
    }

    var specs: [MeetingAgentProcessSpec] { recorded.withLock { $0.0 } }
    var handles: [FakeUsageHandle] { recorded.withLock { $0.1 } }
    var starts: Int { specs.count }

    func start(_ spec: MeetingAgentProcessSpec) throws -> any MeetingAgentProcessHandle {
        let script = scripts.withLock { scripts in
            scripts.isEmpty ? .finish(Data(), exit: 0) : scripts.removeFirst()
        }
        let handle = FakeUsageHandle(script)
        recorded.withLock {
            $0.0.append(spec)
            $0.1.append(handle)
        }
        onStart?()
        return handle
    }
}

private let usageTestNow = Date(timeIntervalSince1970: 2_000_000_000)
private let fakeAgy = URL(fileURLWithPath: "/fake/bin/agy")

private func usageContext(now: Date = usageTestNow) -> UsageFetchContext {
    UsageFetchContext(
        now: now,
        readFile: { _ in nil },
        http: .noop,
        credential: { _ in nil },
        cookieHeader: { _ in nil })
}

/// A private parent folder; the strategy's run folder is `<parent>/run`,
/// which does not exist yet.
private func makeRunParent() throws -> URL {
    let parent = FileManager.default.temporaryDirectory
        .appendingPathComponent("AntigravityCLIUsageTests-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: parent, withIntermediateDirectories: true)
    return parent
}

private func makeStrategy(
    runner: FakeUsageRunner,
    folder: URL,
    gate: AntigravityUsageRunGate = AntigravityUsageRunGate(),
    found: Bool = true,
    timeLimit: Duration = .seconds(60)
) -> AntigravityCLIUsageStrategy {
    AntigravityCLIUsageStrategy(
        locate: { found ? fakeAgy : nil },
        runner: runner,
        gate: gate,
        folder: folder,
        timeLimit: timeLimit,
        environment: { AntigravityCLIUsageStrategy.makeEnvironment() })
}

private let goodScript = FakeUsageHandle.Script.finish(Data(antigravityUsageFixture.utf8), exit: 0)

@Suite("Antigravity agy -p /usage strategy")
struct AntigravityCLIUsageStrategyTests {
    @Test("isAvailable follows the locator and starts no process")
    func availability() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([goodScript])
        let folder = parent.appendingPathComponent("run")

        #expect(await makeStrategy(runner: runner, folder: folder).isAvailable(usageContext()))
        #expect(
            await !makeStrategy(runner: runner, folder: folder, found: false)
                .isAvailable(usageContext()))
        #expect(runner.starts == 0)
        #expect(!FileManager.default.fileExists(atPath: folder.path))
    }

    @Test("The run is fixed: arguments, five environment keys, private folder, no input")
    func fixedSpec() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([goodScript])
        let folder = parent.appendingPathComponent("run")

        let snapshot = try await makeStrategy(runner: runner, folder: folder)
            .fetch(usageContext())

        let spec = try #require(runner.specs.first)
        #expect(spec.executableURL == fakeAgy)
        #expect(spec.arguments == ["-p", "/usage"])
        #expect(
            Set(spec.environment.keys)
                == ["PATH", "HOME", "USER", "LOGNAME", "RAFU_AGENT_EVENTS_IGNORE"])
        #expect(spec.environment["RAFU_AGENT_EVENTS_IGNORE"] == "1")
        #expect(!spec.environment.keys.contains { $0.hasPrefix("RAFU_CANVAS") })
        #expect(spec.currentDirectoryURL == folder)
        #expect(spec.standardInput == nil)

        #expect(snapshot.providerID == .antigravity)
        #expect(snapshot.source == .localReport)
        #expect(snapshot.windows.count == 4)
        #expect(snapshot.identity == nil)
        #expect(snapshot.costLine == nil)

        var info = stat()
        #expect(lstat(folder.path, &info) == 0)
        #expect(info.st_mode & 0o777 == 0o700)
    }

    @Test("No agy means not found and no start")
    func notFound() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([goodScript])
        await #expect(throws: AntigravityCLIUsageError.notFound) {
            _ = try await makeStrategy(
                runner: runner, folder: parent.appendingPathComponent("run"), found: false
            ).fetch(usageContext())
        }
        #expect(runner.starts == 0)
    }

    @Test("A non-zero exit code is a typed failure")
    func failedExit() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([.finish(Data(antigravityUsageFixture.utf8), exit: 1)])
        await #expect(throws: AntigravityCLIUsageError.failed(1)) {
            _ = try await makeStrategy(runner: runner, folder: parent.appendingPathComponent("run"))
                .fetch(usageContext())
        }
    }

    @Test("Bad output gives no snapshot")
    func badOutput() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([.finish(Data("Gemini Models\t40%\n".utf8), exit: 0)])
        await #expect(throws: AntigravityCLIUsageError.badOutput) {
            _ = try await makeStrategy(runner: runner, folder: parent.appendingPathComponent("run"))
                .fetch(usageContext())
        }
    }

    @Test("Output over 4 KB ends the process and is bad output")
    func tooLong() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([
            .hang(Data(repeating: 0x41, count: AntigravityUsageReport.maximumBytes + 1))
        ])
        await #expect(throws: AntigravityCLIUsageError.badOutput) {
            _ = try await makeStrategy(runner: runner, folder: parent.appendingPathComponent("run"))
                .fetch(usageContext())
        }
        #expect((runner.handles.first?.terminateCalls ?? 0) >= 1)
    }

    @Test("A process that never ends reaches the time limit and is terminated")
    func timeout() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([.hang(Data())])
        await #expect(throws: AntigravityCLIUsageError.timeout) {
            _ = try await makeStrategy(
                runner: runner, folder: parent.appendingPathComponent("run"),
                timeLimit: .milliseconds(20)
            ).fetch(usageContext())
        }
        #expect((runner.handles.first?.terminateCalls ?? 0) >= 1)
    }

    @Test("Cancelling the fetch ends the process")
    func cancellation() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let (started, startedContinuation) = AsyncStream<Void>.makeStream()
        let runner = FakeUsageRunner([.hang(Data())]) { startedContinuation.yield() }
        let strategy = makeStrategy(runner: runner, folder: parent.appendingPathComponent("run"))

        let task = Task { try await strategy.fetch(usageContext()) }
        var iterator = started.makeAsyncIterator()
        _ = await iterator.next()
        task.cancel()
        let result = await task.result
        #expect(throws: CancellationError.self) { try result.get() }
        #expect((runner.handles.first?.terminateCalls ?? 0) >= 1)
    }

    @Test("A folder that is not empty, or is a symbolic link, starts nothing")
    func unsafeFolder() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }

        let full = parent.appendingPathComponent("full")
        try FileManager.default.createDirectory(at: full, withIntermediateDirectories: false)
        try Data("x".utf8).write(to: full.appendingPathComponent("AGENTS.md"))
        let runner = FakeUsageRunner([goodScript, goodScript])
        await #expect(throws: AntigravityCLIUsageError.unsafeFolder) {
            _ = try await makeStrategy(runner: runner, folder: full).fetch(usageContext())
        }

        let target = parent.appendingPathComponent("target")
        try FileManager.default.createDirectory(at: target, withIntermediateDirectories: false)
        let link = parent.appendingPathComponent("link")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
        await #expect(throws: AntigravityCLIUsageError.unsafeFolder) {
            _ = try await makeStrategy(runner: runner, folder: link).fetch(usageContext())
        }
        #expect(runner.starts == 0)
    }

    @Test("The gate: one start inside 5 minutes, a new start after it")
    func gateFloor() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([goodScript, goodScript])
        let strategy = makeStrategy(runner: runner, folder: parent.appendingPathComponent("run"))

        let first = try await strategy.fetch(usageContext())
        let second = try await strategy.fetch(
            usageContext(now: usageTestNow.addingTimeInterval(10)))
        #expect(runner.starts == 1)
        #expect(first == second)

        _ = try await strategy.fetch(usageContext(now: usageTestNow.addingTimeInterval(301)))
        #expect(runner.starts == 2)
    }

    @Test("The gate: a failure inside the floor is not run again before 300 s")
    func gateFailureFloor() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([.finish(Data(), exit: 3), goodScript])
        let strategy = makeStrategy(runner: runner, folder: parent.appendingPathComponent("run"))

        await #expect(throws: AntigravityCLIUsageError.failed(3)) {
            _ = try await strategy.fetch(usageContext())
        }
        await #expect(throws: AntigravityCLIUsageError.failed(3)) {
            _ = try await strategy.fetch(usageContext(now: usageTestNow.addingTimeInterval(299)))
        }
        #expect(runner.starts == 1)
        let snapshot = try await strategy.fetch(
            usageContext(now: usageTestNow.addingTimeInterval(300)))
        #expect(snapshot.windows.count == 4)
        #expect(runner.starts == 2)
    }

    @Test("The gate: two fetches at the same time start one process")
    func gateOneAtATime() async throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let (started, startedContinuation) = AsyncStream<Void>.makeStream()
        let (joined, joinedContinuation) = AsyncStream<Void>.makeStream()
        let runner = FakeUsageRunner([.hang(Data(antigravityUsageFixture.utf8)), goodScript]) {
            startedContinuation.yield()
        }
        let gate = AntigravityUsageRunGate { joinedContinuation.yield() }
        let strategy = makeStrategy(
            runner: runner, folder: parent.appendingPathComponent("run"), gate: gate)

        let first = Task { try await strategy.fetch(usageContext()) }
        var startedIterator = started.makeAsyncIterator()
        _ = await startedIterator.next()
        // Far outside the floor: only the run in flight can stop a second start.
        let second = Task {
            try await strategy.fetch(usageContext(now: usageTestNow.addingTimeInterval(1_000)))
        }
        var joinedIterator = joined.makeAsyncIterator()
        _ = await joinedIterator.next()
        #expect(runner.starts == 1)

        // The hanging run ends as terminated (exit 143), so both callers see
        // the same typed failure from the one run.
        runner.handles.first?.terminate()
        let firstResult = await first.result
        let secondResult = await second.result
        #expect(throws: AntigravityCLIUsageError.failed(143)) { try firstResult.get() }
        #expect(throws: AntigravityCLIUsageError.failed(143)) { try secondResult.get() }
        #expect(runner.starts == 1)
    }

    @Test("The descriptor keeps the desktop app first, stays off and names agy -p /usage")
    func descriptor() {
        let descriptor = AntigravityProvider.descriptor
        #expect(descriptor.id == .antigravity)
        #expect(!descriptor.defaultEnabled)
        #expect(
            descriptor.makeStrategies(usageContext()).map(\.id) == [
                "antigravity.local-oauth", "antigravity.cli-usage",
            ])
        #expect(descriptor.disclosure.contains("agy -p /usage"))
        #expect(descriptor.disclosure.contains("state.vscdb"))
        #expect(!descriptor.disclosure.contains("Canvas"))
        #expect(!descriptor.disclosure.contains("Conductor"))
    }

    @Test("With the desktop app available, the agy strategy is never asked")
    func desktopAppWins() async throws {
        struct AvailableDesktop: UsageFetchStrategy {
            let id = "antigravity.local-oauth"
            func isAvailable(_ context: UsageFetchContext) async -> Bool { true }
            func fetch(_ context: UsageFetchContext) async throws -> UsageSnapshot {
                UsageSnapshot(
                    providerID: .antigravity,
                    windows: [UsageWindow(label: "Gemini", percent: 5, tokens: nil, resetsAt: nil)],
                    costLine: nil, identity: nil)
            }
            func shouldFallback(on error: Error) -> Bool { false }
        }
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let runner = FakeUsageRunner([goodScript])
        let located = Mutex(0)
        let cli = AntigravityCLIUsageStrategy(
            locate: {
                located.withLock { $0 += 1 }
                return fakeAgy
            },
            runner: runner,
            gate: AntigravityUsageRunGate(),
            folder: parent.appendingPathComponent("run"))

        let snapshot = await resolveUsageSnapshot(
            strategies: [AvailableDesktop(), cli], context: usageContext())
        #expect(snapshot?.source == .unspecified)
        #expect(located.withLock { $0 } == 0)
        #expect(runner.starts == 0)
    }

    @Test("The locator takes only a regular, executable agy from the given folders")
    func locator() throws {
        let parent = try makeRunParent()
        defer { try? FileManager.default.removeItem(at: parent) }
        let empty = parent.appendingPathComponent("empty")
        let bin = parent.appendingPathComponent("bin")
        let links = parent.appendingPathComponent("links")
        for folder in [empty, bin, links] {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false)
        }
        #expect(AntigravityCLILocator.locate(directories: [empty.path]) == nil)

        let agy = bin.appendingPathComponent("agy")
        try Data("#!/bin/sh\n".utf8).write(to: agy)
        #expect(AntigravityCLILocator.locate(directories: [bin.path]) == nil)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: agy.path)
        try FileManager.default.createSymbolicLink(
            at: links.appendingPathComponent("agy"), withDestinationURL: agy)

        let found = AntigravityCLILocator.locate(directories: ["relative", empty.path, links.path])
        #expect(found?.resolvingSymlinksInPath().path == agy.resolvingSymlinksInPath().path)
    }
}
