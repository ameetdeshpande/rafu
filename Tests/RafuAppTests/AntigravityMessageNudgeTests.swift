import Foundation
import RafuCore
import Testing

@testable import RafuApp

private let idleScreen = [
    "> Auto mode: edits & safe commands auto-approved (shift+tab to cycle)",
    String(repeating: "─", count: 80),
    "? for shortcuts                                    auto · Gemini 4 Neon · medium", "",
]
private let busyScreen = ["✻ Thinking…", "esc to cancel"]

/// A fake world for the nudge: one terminal, its waiting count, its
/// Ensemble setting, a clock and the scheduled waits. No real terminal,
/// bridge or timer.
@MainActor
private final class NudgeWorld {
    let id = UUID()
    var date = Date(timeIntervalSince1970: 10_000)
    var waiting = 1
    var runsAntigravity = true
    var state: AntigravityTerminalStatus.State? = .idle
    var statusAt = Date(timeIntervalSince1970: 9_000)
    var lastKey: Date?
    var screen: [String]? = idleScreen
    var accepts = true
    var setting: AntigravityMessageNudge.EnsembleSetting? = .init(
        tellsIdleAgent: true, mode: .ask)
    private(set) var typed: [String] = []
    /// The pending waits, newest last. A test runs one by hand.
    private(set) var scheduled: [(delay: TimeInterval, work: @MainActor () -> Void)] = []
    let requests = AgentRequestStore()
    lazy var nudge = AntigravityMessageNudge(
        requests: requests,
        waiting: { [unowned self] in $0 == self.id ? self.waiting : 0 },
        lookup: { [unowned self] in $0 == self.id ? self.terminal : nil },
        setting: { [unowned self] in $0 == self.id ? self.setting : nil },
        schedule: { [unowned self] delay, work in
            self.scheduled.append((delay, work))
            return Task {}
        },
        now: { [unowned self] in self.date },
        entryName: "rafu")

    var terminal: AntigravityMessageNudge.Terminal {
        AntigravityMessageNudge.Terminal(
            runsAntigravity: runsAntigravity,
            status: state.map {
                AntigravityStatusSnapshot(
                    status: AntigravityTerminalStatus(state: $0), sequence: 1,
                    receivedAt: statusAt)
            },
            lastUserKey: lastKey,
            readScreen: { [unowned self] in self.screen },
            typeLine: { [unowned self] line in
                guard self.accepts else { return false }
                self.typed.append(line)
                return true
            })
    }

    var notice: CanvasAgentRequest? {
        requests.requests(for: id).first(where: AntigravityMessageNudge.isMessageNotice)
    }

    func runLastWait() {
        let wait = scheduled.removeLast()
        wait.work()
    }
}

@Suite("Antigravity message nudge")
@MainActor
struct AntigravityMessageNudgeTests {
    @Test("All checks pass: one fixed line, no notice")
    func typesOnce() {
        let world = NudgeWorld()
        world.nudge.waitingChanged(world.id)
        #expect(world.typed == [AntigravityMessageNote.typedLine(entryName: "rafu")])
        #expect(world.notice == nil)
        // One line for each batch: a second look types nothing more.
        world.nudge.evaluate(world.id)
        #expect(world.typed.count == 1)
        #expect(world.notice != nil)
    }

    @Test("A new batch after the inbox emptied gets a new line")
    func newBatch() {
        let world = NudgeWorld()
        world.nudge.waitingChanged(world.id)
        world.waiting = 0
        world.nudge.waitingChanged(world.id)
        world.waiting = 2
        world.nudge.waitingChanged(world.id)
        #expect(world.typed.count == 2)
    }

    @Test("Each failed check alone types nothing")
    func eachCheckRefuses() {
        let cases: [(String, (NudgeWorld) -> Void)] = [
            ("switch off", { $0.setting = .init(tellsIdleAgent: false, mode: .allow) }),
            ("Agent control Off", { $0.setting = .init(tellsIdleAgent: true, mode: .off) }),
            ("no board", { $0.setting = nil }),
            ("no message", { $0.waiting = 0 }),
            ("working", { $0.state = .working }),
            ("done", { $0.state = .done }),
            ("blocked", { $0.state = .blocked }),
            ("no status", { $0.state = nil }),
            ("agy not running", { $0.runsAntigravity = false }),
            ("picker open", { $0.screen = busyScreen }),
            ("no view", { $0.screen = nil }),
            ("terminal refuses", { $0.accepts = false }),
        ]
        for (name, change) in cases {
            let world = NudgeWorld()
            change(world)
            world.nudge.waitingChanged(world.id)
            #expect(world.typed.isEmpty, "\(name)")
        }
    }

    @Test("The idle spell and the key spell wait; a state change cancels the wait")
    func waits() {
        let world = NudgeWorld()
        world.statusAt = world.date.addingTimeInterval(-2)
        world.nudge.waitingChanged(world.id)
        #expect(world.typed.isEmpty)
        #expect(world.scheduled.last?.delay == 3)
        #expect(world.notice == nil)
        // A key 1 s ago: wait 4 s more.
        world.date.addTimeInterval(3)
        world.lastKey = world.date.addingTimeInterval(-1)
        world.runLastWait()
        #expect(world.typed.isEmpty)
        #expect(world.scheduled.last?.delay == 4)
        world.date.addTimeInterval(4)
        world.runLastWait()
        #expect(world.typed.count == 1)
    }

    @Test("At most six lines in ten minutes")
    func rateLimit() {
        let world = NudgeWorld()
        for _ in 0..<8 {
            world.nudge.waitingChanged(world.id)
            world.waiting = 0
            world.nudge.waitingChanged(world.id)
            world.waiting = 1
            world.date.addTimeInterval(30)
        }
        #expect(world.typed.count == 6)
        world.date.addTimeInterval(600)
        world.nudge.waitingChanged(world.id)
        #expect(world.typed.count == 7)
    }

    @Test("Switch off: the Up next notice shows after the idle spell, and closes when read")
    func noticeWithSwitchOff() {
        let world = NudgeWorld()
        world.setting = .init(tellsIdleAgent: false, mode: .ask)
        world.waiting = 3
        world.nudge.waitingChanged(world.id)
        let notice = world.notice
        #expect(notice?.reason == AntigravityMessageNudge.noticeReason)
        #expect(notice?.text == "3 messages wait.")
        world.state = .working
        world.nudge.statusChanged(world.id)
        #expect(world.notice == nil)
        world.state = .idle
        world.nudge.statusChanged(world.id)
        #expect(world.notice != nil)
        world.waiting = 0
        world.nudge.waitingChanged(world.id)
        #expect(world.notice == nil)
    }

    @Test("A permission question keeps the row: no notice beside another request")
    func noNoticeBesideAnotherRequest() {
        let world = NudgeWorld()
        world.setting = .init(tellsIdleAgent: false, mode: .ask)
        let other = CanvasAgentRequest(
            kind: .notice, reason: "Permission request", text: "x", offersSessionAllow: false,
            offersCancel: false)
        _ = world.requests.open(other, controllerID: world.id)
        world.nudge.waitingChanged(world.id)
        #expect(world.notice == nil)
    }

    @Test("Deliver works with the switch off; a failed check turns it into Open terminal")
    func deliver() {
        let world = NudgeWorld()
        world.setting = .init(tellsIdleAgent: false, mode: .off)
        world.nudge.waitingChanged(world.id)
        #expect(world.notice != nil)
        #expect(world.nudge.deliver(world.id))
        #expect(world.typed.count == 1)
        #expect(world.notice == nil)
        #expect(!world.nudge.deliverFails(world.id))
        world.screen = busyScreen
        #expect(!world.nudge.deliver(world.id))
        #expect(world.nudge.deliverFails(world.id))
        #expect(world.typed.count == 1)
        // The next change of state offers Deliver again.
        world.nudge.statusChanged(world.id)
        #expect(!world.nudge.deliverFails(world.id))
    }

    @Test("Deliver needs a waiting message and an idle agy")
    func deliverChecks() {
        let world = NudgeWorld()
        world.waiting = 0
        #expect(!world.nudge.deliver(world.id))
        world.waiting = 1
        world.state = .working
        #expect(!world.nudge.deliver(world.id))
        #expect(world.typed.isEmpty)
    }

    @Test("The badge words")
    func words() {
        #expect(AntigravityMessageNudge.badgeText(count: 1) == "1 message waits")
        #expect(AntigravityMessageNudge.badgeText(count: 4) == "4 messages wait")
    }
}
