import Foundation
import RafuCore
import Synchronization
import Testing

@testable import RafuApp

/// A runner that starts no process. It counts calls and records what it got.
private final class FakeRunner: ConductorProbeCommandRunning, Sendable {
    struct Call: Sendable {
        let executableURL: URL
        let arguments: [String]
        let environment: [String: String]
        let outputPolicy: ConductorProbeOutputPolicy
    }

    private let calls = Mutex<[Call]>([])
    private let result: Mutex<ConductorProbeCommandOutcome>

    init(_ result: ConductorProbeCommandOutcome) { self.result = Mutex(result) }

    var recorded: [Call] { calls.withLock { $0 } }

    func run(
        executableURL: URL, arguments: [String], environment: [String: String],
        outputPolicy: ConductorProbeOutputPolicy
    ) async -> ConductorProbeCommandOutcome {
        calls.withLock {
            $0.append(
                Call(
                    executableURL: executableURL, arguments: arguments, environment: environment,
                    outputPolicy: outputPolicy))
        }
        return result.withLock { $0 }
    }
}

private func completed(
    _ text: String, exit: Int32, error: String = ""
) -> ConductorProbeCommandOutcome {
    .completed(
        ConductorProbeCompletion(
            terminationStatus: exit, standardOutput: Data(text.utf8),
            standardError: Data(error.utf8)))
}

private final class Clock: Sendable {
    private let value: Mutex<Date>
    init(_ date: Date) { value = Mutex(date) }
    var now: Date {
        get { value.withLock { $0 } }
        set { value.withLock { $0 = newValue } }
    }
}

private let folder = "/Users/tester/.claude-work"
private let executableURL = URL(fileURLWithPath: "/opt/tools/bin/claude")
private let signedInJSON =
    #"{"loggedIn":true,"authMethod":"oauth","apiProvider":"firstParty","subscriptionType":"max","email":"a@example.com","configDirectory":"\#(folder)"}"#

private func checker(
    runner: FakeRunner, executable: URL? = executableURL, folderExists: Bool = true,
    clock: Clock = Clock(Date(timeIntervalSince1970: 1_000))
) -> AgentProfileChecker {
    AgentProfileChecker(
        runner: runner, executable: { _ in executable }, isDirectory: { _ in folderExists },
        home: "/Users/tester", userName: "tester", now: { clock.now })
}

private let claudeProfile = AgentProfile(kind: .claude, name: "Work", configDirectory: folder)
private let codexProfile = AgentProfile(
    kind: .codex, name: "Team", configDirectory: "/Users/tester/.codex-team")

@Suite("Agent profile checker")
struct AgentProfileCheckerTests {
    @Test("A missing folder gives folder missing and never starts the CLI")
    func folderMissing() async {
        let runner = FakeRunner(completed(signedInJSON, exit: 0))
        let status = await checker(runner: runner, folderExists: false)
            .check(.profile(claudeProfile), includesEmail: false)
        #expect(status == AgentProfileStatus(state: .folderMissing))
        #expect(runner.recorded.isEmpty)
    }

    @Test("No executable gives not installed and no run")
    func notInstalled() async {
        let runner = FakeRunner(completed(signedInJSON, exit: 0))
        let status = await checker(runner: runner, executable: nil)
            .check(.profile(claudeProfile), includesEmail: false)
        #expect(status == AgentProfileStatus(state: .notInstalled))
        #expect(runner.recorded.isEmpty)
    }

    @Test("A profile run has exactly five environment keys; the default has four")
    func environmentKeys() async throws {
        let runner = FakeRunner(completed(signedInJSON, exit: 0))
        let subject = checker(runner: runner)
        _ = await subject.check(.profile(claudeProfile), includesEmail: false)
        _ = await subject.check(.default(.claude), includesEmail: false)
        let calls = runner.recorded
        #expect(calls.count == 2)

        let profileCall = calls[0]
        #expect(
            Set(profileCall.environment.keys)
                == ["PATH", "HOME", "USER", "LOGNAME", "CLAUDE_CONFIG_DIR"])
        #expect(profileCall.environment["CLAUDE_CONFIG_DIR"] == folder)
        #expect(profileCall.environment["HOME"] == "/Users/tester")
        #expect(profileCall.environment["USER"] == "tester")
        #expect(profileCall.environment["LOGNAME"] == "tester")
        let path = try #require(profileCall.environment["PATH"])
        #expect(path.hasPrefix("/opt/tools/bin:"))
        #expect(profileCall.arguments == ["auth", "status", "--json"])
        #expect(profileCall.outputPolicy == .capture)
        #expect(profileCall.executableURL == executableURL)

        let defaultCall = calls[1]
        #expect(Set(defaultCall.environment.keys) == ["PATH", "HOME", "USER", "LOGNAME"])
        for call in calls {
            for key in call.environment.keys {
                #expect(!key.hasPrefix("ANTHROPIC_"))
                #expect(!key.hasPrefix("OPENAI_"))
            }
        }
    }

    @Test("Codex runs `login status` with CODEX_HOME and reads both streams")
    func codex() async {
        let runner = FakeRunner(completed("", exit: 0, error: "Logged in using ChatGPT\n"))
        let status = await checker(runner: runner, executable: URL(fileURLWithPath: "/bin/codex"))
            .check(.profile(codexProfile), includesEmail: false)
        #expect(status == AgentProfileStatus(state: .signedIn, kindWord: "ChatGPT"))
        let call = runner.recorded.first
        #expect(call?.arguments == ["login", "status"])
        #expect(call?.environment["CODEX_HOME"] == "/Users/tester/.codex-team")
        #expect(call?.environment["CLAUDE_CONFIG_DIR"] == nil)
    }

    @Test("The email is in the result only when the check asked for it")
    func email() async {
        let runner = FakeRunner(completed(signedInJSON, exit: 0))
        let subject = checker(runner: runner)
        let without = await subject.check(.profile(claudeProfile), includesEmail: false)
        #expect(without.email == nil)
        #expect(without.kindWord == "Subscription")
        let with = await subject.check(.profile(claudeProfile), includesEmail: true)
        #expect(with.email == "a@example.com")
    }

    @Test(
        "A run that did not finish cannot be checked",
        arguments: [
            ConductorProbeCommandOutcome.timedOut, .couldNotLaunch, .outputLimitExceeded,
            .cancelled,
        ])
    func unfinished(outcome: ConductorProbeCommandOutcome) async {
        let status = await checker(runner: FakeRunner(outcome))
            .check(.profile(claudeProfile), includesEmail: false)
        #expect(status == AgentProfileStatus(state: .couldNotCheck))
    }

    @Test("The cache gives the value before 10 minutes and nothing after")
    func cacheAge() async {
        let clock = Clock(Date(timeIntervalSince1970: 1_000))
        let runner = FakeRunner(completed(signedInJSON, exit: 0))
        let subject = checker(runner: runner, clock: clock)
        let target = AgentProfileChecker.Target.profile(claudeProfile)
        #expect(await subject.cached(target) == nil)

        let status = await subject.check(target, includesEmail: false)
        #expect(await subject.cached(target) == status)
        clock.now = Date(timeIntervalSince1970: 1_000 + 599)
        #expect(await subject.cached(target) == status)
        clock.now = Date(timeIntervalSince1970: 1_000 + 601)
        #expect(await subject.cached(target) == nil)
        #expect(await subject.cached(target, maxAge: 3_600) == status)
    }

    @Test("Forget clears one entry and keeps the others")
    func forget() async {
        let runner = FakeRunner(completed(signedInJSON, exit: 0))
        let subject = checker(runner: runner)
        let first = AgentProfileChecker.Target.profile(claudeProfile)
        let second = AgentProfileChecker.Target.default(.claude)
        _ = await subject.check(first, includesEmail: false)
        _ = await subject.check(second, includesEmail: false)
        await subject.forget(first)
        #expect(await subject.cached(first) == nil)
        #expect(await subject.cached(second) != nil)
    }

    @MainActor
    @Test("A check with the email never writes it into the store's defaults")
    func noDefaultsWrite() async throws {
        let name = "rafu-agent-checker-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defer { defaults.removePersistentDomain(forName: name) }
        let store = AgentProfileStore(defaults: defaults)
        let profile = try store.add(
            kind: .claude, name: "Work", folder: folder, home: "/Users/tester",
            isDirectory: { _ in true }
        ).get()
        let runner = FakeRunner(completed(signedInJSON, exit: 0))
        let status = await checker(runner: runner).check(.profile(profile), includesEmail: true)
        #expect(status.email == "a@example.com")
        let stored = try #require(defaults.data(forKey: AgentProfileStore.key))
        #expect(!String(decoding: stored, as: UTF8.self).contains("@"))
        for value in defaults.dictionaryRepresentation().values {
            #expect(!String(describing: value).contains("a@example.com"))
        }
    }
}
