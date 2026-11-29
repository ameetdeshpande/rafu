import Foundation
import Observation

/// One app-wide result of the agent CLI check (`AgentTerminalLaunchService
/// .options()`), shared by the Agents pane, the command palette and the
/// Agent Terminal sheet, so the surfaces never run their own copies.
///
/// A check starts one probe process and one sign-in process for each
/// installed agent. It runs only when a surface asks and the last result is
/// missing or older than `maximumAge`, or on Check Again. A request while a
/// check runs joins that check; it never starts a second one. No timer.
@Observable
@MainActor
final class AgentAvailabilityStore {
    static let shared = AgentAvailabilityStore()

    typealias Runner = @MainActor () async -> [AgentTerminalOption]

    /// The same age as the profile checks (`AgentProfilesModel.staleAge`).
    static let defaultMaximumAge: TimeInterval = 600

    /// `nil` while no result exists or a check runs: the surfaces show
    /// "Checking…" rows then, never an empty list or an old answer.
    private(set) var options: [AgentTerminalOption]?
    private(set) var checkedAt: Date?
    private(set) var isChecking = false

    @ObservationIgnored private let runner: Runner
    @ObservationIgnored private let now: @MainActor () -> Date
    @ObservationIgnored private let maximumAge: TimeInterval
    @ObservationIgnored private var inFlight: Task<[AgentTerminalOption], Never>?

    init(
        runner: @escaping Runner = AgentAvailabilityStore.liveRunner,
        now: @escaping @MainActor () -> Date = { Date() },
        maximumAge: TimeInterval = AgentAvailabilityStore.defaultMaximumAge
    ) {
        self.runner = runner
        self.now = now
        self.maximumAge = maximumAge
    }

    /// `options()` needs no workspace: the root is used only to build a
    /// process specification, which the check never does.
    static let liveRunner: Runner = {
        await AgentTerminalLaunchService(
            workspaceRoot: FileManager.default.homeDirectoryForCurrentUser
        ).options()
    }

    /// True when there is no result, or the result is older than the limit.
    var isStale: Bool {
        guard options != nil, let checkedAt else { return true }
        return now().timeIntervalSince(checkedAt) > maximumAge
    }

    /// Checks when the result is missing or old; else does nothing.
    func refreshIfStale() async {
        guard isStale || inFlight != nil else { return }
        await refresh()
    }

    /// Check Again: one new check, or joins the check that runs now.
    func refresh() async {
        if let inFlight {
            _ = await inFlight.value
            return
        }
        isChecking = true
        options = nil
        let runner = runner
        let task = Task { @MainActor in await runner() }
        inFlight = task
        let result = await task.value
        inFlight = nil
        options = result
        checkedAt = now()
        isChecking = false
    }

    /// The option of one agent in the last result.
    func option(for id: ConductorCLIID) -> AgentTerminalOption? {
        options?.first { $0.id == id }
    }
}
