import Foundation
import Testing

@testable import RafuApp

/// The one app-wide agent check. No test starts a real agent CLI: the
/// runner is injected.
@Suite("Agent availability store")
@MainActor
struct AgentAvailabilityStoreTests {
    @MainActor
    private final class Runs {
        var count = 0
        var continuation: CheckedContinuation<Void, Never>?
    }

    private static func option(_ id: ConductorCLIID) -> AgentTerminalOption {
        AgentTerminalOption(
            id: id, displayName: id.displayName, icon: ConductorCLIIcons.icon(for: id),
            availability: .ready(URL(fileURLWithPath: "/usr/bin/true")), curatedModels: [],
            defaultModel: nil, launchVerificationNote: nil)
    }

    @Test("Two surfaces that ask within 10 minutes share one check")
    func twoSurfacesOneRun() async {
        let runs = Runs()
        var clock = Date(timeIntervalSince1970: 1_000)
        let store = AgentAvailabilityStore(
            runner: {
                runs.count += 1
                return [Self.option(.claudeCode)]
            },
            now: { clock })
        #expect(store.options == nil)
        #expect(store.isStale)
        await store.refreshIfStale()
        await store.refreshIfStale()
        #expect(runs.count == 1)
        #expect(store.options?.map(\.id) == [.claudeCode])
        clock = clock.addingTimeInterval(AgentAvailabilityStore.defaultMaximumAge + 1)
        #expect(store.isStale)
        await store.refreshIfStale()
        #expect(runs.count == 2)
    }

    @Test("Check Again always runs, and a request during a check joins it")
    func requestJoinsRunningCheck() async {
        let runs = Runs()
        let store = AgentAvailabilityStore(runner: {
            runs.count += 1
            if runs.count == 1 {
                await withCheckedContinuation { runs.continuation = $0 }
            }
            return [Self.option(.codex)]
        })
        let first = Task { await store.refresh() }
        for _ in 0..<1_000 where runs.continuation == nil { await Task.yield() }
        #expect(store.isChecking)
        #expect(store.options == nil)
        let second = Task { await store.refresh() }
        await Task.yield()
        runs.continuation?.resume()
        await first.value
        await second.value
        #expect(runs.count == 1)
        #expect(!store.isChecking)
        #expect(store.option(for: .codex) != nil)
        await store.refresh()
        #expect(runs.count == 2)
    }
}
