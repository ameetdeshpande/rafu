import Darwin
import Foundation
import RafuCore
import os

/// Reads Antigravity quota with a hidden `agy -p /usage` run, for a user who
/// has only the `agy` command line program (no desktop app `state.vscdb`).
/// This is the second strategy of the `antigravity` provider; the desktop-app
/// strategy stays first and wins when it is available.
///
/// The run is fixed (the proposed decision record about a hidden
/// `agy -p /usage` run for the Antigravity usage card): `agy` by its resolved
/// absolute path in the curated search path, arguments exactly
/// `["-p", "/usage"]`, standard input `/dev/null`, a private empty folder of
/// Rafu as the working folder, and an environment of `PATH`, `HOME`, `USER`,
/// `LOGNAME` and `RAFU_AGENT_EVENTS_IGNORE=1`. No user text, file, Rafu-held
/// credential or `RAFU_CANVAS_*` value goes to the process. At most one run
/// in 5 minutes, one at a time, 15 s and 4 KB at most.
///
/// It reuses the hidden process runner of the meeting agent read-only
/// (`MeetingAgentProcessRunning`): process-group end, quit path, test seam.
nonisolated struct AntigravityCLIUsageStrategy: UsageFetchStrategy {
    let id = "antigravity.cli-usage"

    typealias Locate = @Sendable () -> URL?

    /// The marker that tells Rafu's own agent-event hook helper to do
    /// nothing for this run, so it never makes a ghost session.
    static let ignoreEventsKey = "RAFU_AGENT_EVENTS_IGNORE"
    static let arguments = ["-p", "/usage"]
    static let defaultTimeLimit: Duration = .seconds(15)

    private let locate: Locate
    private let runner: any MeetingAgentProcessRunning
    private let gate: AntigravityUsageRunGate
    private let folder: URL
    private let timeLimit: Duration
    private let environment: @Sendable () -> [String: String]

    init(
        locate: @escaping Locate = { AntigravityCLILocator.locate() },
        runner: any MeetingAgentProcessRunning = MeetingAgentSystemProcessRunner(),
        gate: AntigravityUsageRunGate = .shared,
        folder: URL = AntigravityUsageRunFolder.defaultURL,
        timeLimit: Duration = Self.defaultTimeLimit,
        environment: @escaping @Sendable () -> [String: String] = {
            AntigravityCLIUsageStrategy.makeEnvironment()
        }
    ) {
        self.locate = locate
        self.runner = runner
        self.gate = gate
        self.folder = folder
        self.timeLimit = timeLimit
        self.environment = environment
    }

    /// The four keys of each hidden agent run plus the ignore marker.
    static func makeEnvironment() -> [String: String] {
        var environment = MeetingAgentEnvironment.make()
        environment[ignoreEventsKey] = "1"
        return environment
    }

    /// A file check only. Connect calls this, so it must never start a process.
    func isAvailable(_ context: UsageFetchContext) async -> Bool {
        locate() != nil
    }

    func fetch(_ context: UsageFetchContext) async throws -> UsageSnapshot {
        guard let executable = locate() else { throw AntigravityCLIUsageError.notFound }
        let spec = MeetingAgentProcessSpec(
            executableURL: executable,
            arguments: Self.arguments,
            environment: environment(),
            currentDirectoryURL: folder,
            standardInput: nil)
        let runner = runner
        let timeLimit = timeLimit
        let windows = try await gate.windows(now: context.now) {
            try await AntigravityUsageRun.run(spec: spec, runner: runner, timeLimit: timeLimit)
        }
        return UsageSnapshot(
            providerID: .antigravity,
            windows: windows,
            costLine: nil,
            identity: nil,
            source: .localReport)
    }

    func shouldFallback(on error: Error) -> Bool { false }
}

/// One run at a time, at most one start in `minimumInterval`, and the result
/// of the last run. The clock is the `now` of the fetch context, so tests
/// need no sleep. Rafu and Rafu Lightning each have their own gate.
actor AntigravityUsageRunGate {
    static let shared = AntigravityUsageRunGate()
    static let minimumInterval: TimeInterval = 300

    private let onJoin: (@Sendable () -> Void)?
    private var lastStart: Date?
    private var lastResult: Result<[UsageWindow], any Error>?
    private var inFlight: Task<[UsageWindow], any Error>?

    /// `onJoin` is a test seam: it runs when a caller joins a run in flight.
    init(onJoin: (@Sendable () -> Void)? = nil) {
        self.onJoin = onJoin
    }

    /// Joins the run in flight; inside the floor returns the result of the
    /// last run (a failure throws again; the refresh model keeps the last good
    /// value as stale); else starts `run` and keeps its result.
    func windows(
        now: Date, run: @escaping @Sendable () async throws -> [UsageWindow]
    ) async throws -> [UsageWindow] {
        if let inFlight {
            onJoin?()
            return try await inFlight.value
        }
        if let lastStart, let lastResult {
            let elapsed = now.timeIntervalSince(lastStart)
            if elapsed >= 0, elapsed < Self.minimumInterval {
                return try lastResult.get()
            }
        }
        lastStart = now
        let task = Task { try await run() }
        inFlight = task
        let result = await withTaskCancellationHandler {
            await task.result
        } onCancel: {
            task.cancel()
        }
        inFlight = nil
        lastResult = result
        return try result.get()
    }
}

/// The run itself: start, read at most `maximumBytes + 1` bytes, end on the
/// time limit or on cancellation, then parse.
nonisolated enum AntigravityUsageRun {
    private static let log = Logger(subsystem: "dev.vatsalsaglani.rafu", category: "usage")

    private enum Outcome: Sendable {
        case finished(Data, MeetingAgentTermination)
        case tooLong
        case timedOut
        case cancelled
    }

    static func run(
        spec: MeetingAgentProcessSpec,
        runner: any MeetingAgentProcessRunning,
        timeLimit: Duration
    ) async throws -> [UsageWindow] {
        do {
            let windows = try await runChecked(spec: spec, runner: runner, timeLimit: timeLimit)
            log.info("Antigravity usage run: state=ok exit=0")
            return windows
        } catch let error as AntigravityCLIUsageError {
            if case .failed(let code) = error {
                log.info("Antigravity usage run: state=failed exit=\(code, privacy: .public)")
            } else {
                log.info("Antigravity usage run: state=\(error.logState, privacy: .public)")
            }
            throw error
        } catch is CancellationError {
            log.info("Antigravity usage run: state=cancelled")
            throw CancellationError()
        } catch {
            // `Process.run()` failed; its description can name a path.
            log.info("Antigravity usage run: state=start-failed")
            throw error
        }
    }

    private static func runChecked(
        spec: MeetingAgentProcessSpec,
        runner: any MeetingAgentProcessRunning,
        timeLimit: Duration
    ) async throws -> [UsageWindow] {
        try Task.checkCancellation()
        try AntigravityUsageRunFolder.prepare(spec.currentDirectoryURL)
        let handle = try runner.start(spec)
        let outcome = await withTaskCancellationHandler {
            await race(handle: handle, timeLimit: timeLimit)
        } onCancel: {
            handle.terminate()
        }
        switch outcome {
        case .cancelled:
            handle.terminate()
            _ = await handle.termination()
            throw CancellationError()
        case .timedOut:
            handle.terminate()
            _ = await handle.termination()
            throw AntigravityCLIUsageError.timeout
        case .tooLong:
            handle.terminate()
            _ = await handle.termination()
            throw AntigravityCLIUsageError.badOutput
        case .finished(let data, let termination):
            guard termination.exitCode == 0 else {
                throw AntigravityCLIUsageError.failed(termination.exitCode)
            }
            return try AntigravityUsageReport.windows(from: data)
        }
    }

    /// The first of: the process ends, the output is too long, the time limit.
    private static func race(
        handle: any MeetingAgentProcessHandle, timeLimit: Duration
    ) async -> Outcome {
        await withTaskGroup(of: Outcome.self) { group in
            group.addTask {
                var data = Data()
                for await chunk in handle.output {
                    data.append(chunk)
                    if data.count > AntigravityUsageReport.maximumBytes { return .tooLong }
                }
                if Task.isCancelled { return .cancelled }
                return .finished(data, await handle.termination())
            }
            group.addTask {
                do {
                    try await Task.sleep(for: timeLimit, clock: .continuous)
                    return .timedOut
                } catch {
                    return .cancelled
                }
            }
            let first = await group.next() ?? .cancelled
            group.cancelAll()
            // Each child returns at once when cancelled, except the reader in
            // `handle.termination()`, which the caller's terminate() ends.
            if case .finished = first { return first }
            handle.terminate()
            return first
        }
    }
}

/// Finds `agy` as a regular, executable file in the curated search path, in
/// order, after symbolic links resolve. An `agy` in another folder is "not
/// available" for the hidden run. No shell, no `which`; the user's shell
/// `PATH` is never read.
nonisolated enum AntigravityCLILocator {
    static let executableName = "agy"

    static func locate(
        directories: [String] = RafuConductorEnvironment.curatedPath.split(separator: ":").map(
            String.init)
    ) -> URL? {
        for directory in directories where directory.hasPrefix("/") {
            let resolved = URL(fileURLWithPath: directory, isDirectory: true)
                .appendingPathComponent(executableName, isDirectory: false)
                .resolvingSymlinksInPath()
            var info = stat()
            guard lstat(resolved.path, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG,
                FileManager.default.isExecutableFile(atPath: resolved.path)
            else { continue }
            return resolved
        }
        return nil
    }
}

/// The one fixed, private, empty working folder of the hidden run:
/// `<temporary folder>/AntigravityUsageRun-<app variant>/`, mode 0700. One
/// fixed folder (not a new one for each run), because `agy` can keep state
/// for each folder. The release app and Rafu Lightning use different folders.
nonisolated enum AntigravityUsageRunFolder {
    static var defaultURL: URL {
        FileManager.default.temporaryDirectory.appendingPathComponent(
            "AntigravityUsageRun-\(RafuAppIdentity.current.executableName)", isDirectory: true)
    }

    /// Makes the folder when it is absent; then checks that it is a real
    /// folder (not a symbolic link), owned by this user, mode 0700, and empty.
    static func prepare(_ url: URL) throws(AntigravityCLIUsageError) {
        if mkdir(url.path, 0o700) != 0, errno != EEXIST { throw .unsafeFolder }
        var info = stat()
        guard lstat(url.path, &info) == 0, (info.st_mode & S_IFMT) == S_IFDIR,
            info.st_uid == getuid(), chmod(url.path, 0o700) == 0
        else { throw .unsafeFolder }
        guard let entries = try? FileManager.default.contentsOfDirectory(atPath: url.path),
            entries.isEmpty
        else { throw .unsafeFolder }
    }
}
