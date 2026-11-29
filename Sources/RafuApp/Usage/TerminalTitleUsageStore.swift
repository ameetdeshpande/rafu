import Foundation
import Observation
import RafuCore
import RafuWidgetShared

/// Pure rules that turn an account snapshot and a share into the numbers of
/// a terminal title bar mark, and into its words.
nonisolated enum TerminalTitleUsageValue {
    /// The used percent of the account window with this short label ("5h" or
    /// "7d"), or `nil` when the window has no valid percent. A window with
    /// tokens only (a Claude Code account that is not connected) gives `nil`.
    static func usedPercent(in snapshot: UsageSnapshot?, label: String) -> Double? {
        guard let snapshot else { return nil }
        return snapshot.windows.first {
            UsageWindowPresentation.shortLabel(for: $0) == label
        }.flatMap(UsageWindowPresentation.usedPercent)
    }

    static func make(
        accountName: String?, snapshot: UsageSnapshot?, share: SessionTokenShare.Share?
    ) -> TerminalTitleUsageRingsValue {
        TerminalTitleUsageRingsValue(
            accountName: accountName,
            fiveHourUsedPercent: usedPercent(in: snapshot, label: "5h"),
            weeklyUsedPercent: usedPercent(in: snapshot, label: "7d"),
            terminalSharePercent: share?.percent)
    }

    /// "This terminal: about 31% of Personal's tokens in this 5-hour window
    /// (184K tokens, on this Mac)." Never an exact number: the share counts
    /// only this Mac, and a provider can weigh cached tokens in another way.
    static func shareLine(share: SessionTokenShare.Share, accountName: String?) -> String {
        let owner =
            accountName.flatMap { $0.isEmpty ? nil : "\($0)\u{2019}s" } ?? "this account\u{2019}s"
        let percent = TerminalTitleRingsLayout.whole(share.percent)
        let tokens = UsageFormat.compactTokenCount(share.sessionTokens)
        return
            "This terminal: about \(percent)% of \(owner) tokens in this 5-hour window (\(tokens) tokens, on this Mac)."
    }
}

/// The values behind the usage marks in Ensemble terminal title bars: the
/// share each terminal made, the popover that shows it, and which marks are
/// on screen.
///
/// The share is read off the main actor, one account at a time, and only
/// after a turn ended or usage was refreshed (the header asks). A newer
/// request for a terminal replaces a waiting one. There is no timer.
@MainActor
@Observable
final class TerminalTitleUsageStore {
    static let shared = TerminalTitleUsageStore()

    /// Reads the shares of one group. Test seam; the app reads files.
    typealias Reader =
        @Sendable (TerminalShareGroup) async -> [CanvasCardID:
        SessionTokenShare.Share]

    /// What one terminal asks for.
    nonisolated struct Request: Hashable, Sendable {
        let kind: AgentProfileKind
        let root: URL
        let sessionID: String

        func sameAccount(as other: Request) -> Bool {
            kind == other.kind && root == other.root
        }
    }

    /// The share of each terminal that has one.
    private(set) var shares: [CanvasCardID: SessionTokenShare.Share] = [:]
    /// The terminal whose usage popover is open. A board reads it to leave
    /// the keys to the popover.
    private(set) var presentedCard: CanvasCardID?
    /// Terminals whose header has a place for the popover now.
    private(set) var anchoredCards: Set<CanvasCardID> = []

    /// Terminals whose marks draw now. Only the count matters to the usage
    /// schedule, so no view observes it.
    @ObservationIgnored private var drawnCards: Set<CanvasCardID> = []
    @ObservationIgnored private var pending: [CanvasCardID: Request] = [:]
    @ObservationIgnored private var queue: [CanvasCardID] = []
    @ObservationIgnored private var running: Running?
    @ObservationIgnored private let reader: Reader
    @ObservationIgnored private let now: @MainActor () -> Date
    @ObservationIgnored private let surfaceChanged: @MainActor (Bool) -> Void

    private struct Running {
        let id = UUID()
        var cards: Set<CanvasCardID>
        var task: Task<Void, Never>?
    }

    init(
        reader: @escaping Reader = { await TerminalShareReader.shares(for: $0) },
        now: @escaping @MainActor () -> Date = { Date() },
        surfaceChanged: @escaping @MainActor (Bool) -> Void = {
            NotchCompanionModel.shared.ringBoardChanged(isShowing: $0)
        }
    ) {
        self.reader = reader
        self.now = now
        self.surfaceChanged = surfaceChanged
    }

    // MARK: Surface

    /// A board with a mark on screen counts as a usage surface: the 300-second
    /// fallback read keeps running for it.
    var hasRingBoard: Bool { !drawnCards.isEmpty }

    /// The mark of `card` draws (`true`) or stops drawing (`false`).
    func setDrawn(_ isDrawn: Bool, card: CanvasCardID) {
        let before = hasRingBoard
        if isDrawn { drawnCards.insert(card) } else { drawnCards.remove(card) }
        if hasRingBoard != before { surfaceChanged(hasRingBoard) }
    }

    // MARK: Popover

    func setAnchored(_ isAnchored: Bool, card: CanvasCardID) {
        if isAnchored {
            anchoredCards.insert(card)
        } else {
            anchoredCards.remove(card)
            if presentedCard == card { presentedCard = nil }
        }
    }

    /// True when the header of `card` can show the popover.
    func canShow(_ card: CanvasCardID) -> Bool { anchoredCards.contains(card) }

    /// Opens the popover of `card` when its header can show it.
    func show(_ card: CanvasCardID) {
        guard anchoredCards.contains(card) else { return }
        presentedCard = card
    }

    func dismiss(_ card: CanvasCardID) {
        if presentedCard == card { presentedCard = nil }
    }

    // MARK: Share

    /// Asks for the share of `card`. With no request (no agent, no session)
    /// the terminal has no share. A request for a terminal that waits
    /// replaces the older one.
    func request(_ request: Request?, card: CanvasCardID) {
        guard let request else {
            forget(card: card)
            return
        }
        if pending[card] == nil { queue.append(card) }
        pending[card] = request
        startIfIdle()
    }

    /// Drops the share and any read of `card`. Cancels the running read when
    /// no other terminal waits for it.
    func forget(card: CanvasCardID) {
        pending[card] = nil
        queue.removeAll { $0 == card }
        if shares[card] != nil { shares[card] = nil }
        if var current = running, current.cards.contains(card) {
            current.cards.remove(card)
            if current.cards.isEmpty {
                current.task?.cancel()
                running = nil
                startIfIdle()
            } else {
                running = current
            }
        }
    }

    /// Returns when no read runs and none waits. For tests, which await it
    /// instead of sleeping.
    func settle() async {
        while let task = running?.task { await task.value }
    }

    private func startIfIdle() {
        guard running == nil, let first = queue.first, let lead = pending[first] else { return }
        let members = queue.filter { pending[$0]?.sameAccount(as: lead) == true }
        var sessions: [CanvasCardID: String] = [:]
        for card in members {
            sessions[card] = pending[card]?.sessionID
            pending[card] = nil
        }
        queue.removeAll { members.contains($0) }
        let group = TerminalShareGroup(
            kind: lead.kind, root: lead.root, sessions: sessions, now: now())
        var current = Running(cards: Set(members))
        let id = current.id
        let reader = reader
        current.task = Task { [weak self] in
            let result = await reader(group)
            guard !Task.isCancelled else { return }
            self?.finish(id: id, result: result)
        }
        running = current
    }

    private func finish(id: UUID, result: [CanvasCardID: SessionTokenShare.Share]) {
        guard let current = running, current.id == id else { return }
        for card in current.cards {
            if let share = result[card] {
                if shares[card] != share { shares[card] = share }
            } else if shares[card] != nil {
                shares[card] = nil
            }
        }
        running = nil
        startIfIdle()
    }
}
