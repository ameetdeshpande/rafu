import Foundation
import RafuCore
import Testing

@testable import RafuApp

@Suite("Meeting speaker identity")
struct MeetingSpeakerIdentityTests {
    @Test("Me is always the accent; far speakers take the roles in the order of their first turn")
    func tones() {
        let order: [MeetingSpeakerLabel] = [.speaker(2), .me, .speaker(1), .them]
        #expect(MeetingSpeakerIdentity.tone(for: .me, in: order) == .accent)
        #expect(MeetingSpeakerIdentity.tone(for: .speaker(2), in: order) == .type)
        #expect(MeetingSpeakerIdentity.tone(for: .speaker(1), in: order) == .string)
        #expect(MeetingSpeakerIdentity.tone(for: .them, in: order) == .keyword)
    }

    @Test("The roles repeat after five far speakers, and no far speaker takes the accent")
    func tonesRepeat() {
        let order: [MeetingSpeakerLabel] = [.me] + (1...7).map { .speaker($0) }
        let tones = order.map { MeetingSpeakerIdentity.tone(for: $0, in: order) }
        #expect(tones[1] == tones[6])
        #expect(tones[2] == tones[7])
        let far = tones.dropFirst()
        let hasAccent = far.contains(.accent)
        #expect(!hasAccent)
        #expect(Set(tones[1...5]).count == 5)
    }

    @Test("A label with no turn yet still gets a stable role")
    func toneOutsideOrder() {
        #expect(MeetingSpeakerIdentity.tone(for: .me, in: []) == .accent)
        #expect(MeetingSpeakerIdentity.tone(for: .them, in: []) == .type)
        #expect(MeetingSpeakerIdentity.tone(for: .speaker(1), in: []) == .type)
        #expect(MeetingSpeakerIdentity.tone(for: .speaker(2), in: []) == .string)
        #expect(MeetingSpeakerIdentity.tone(for: .speaker(6), in: []) == .type)
        #expect(MeetingSpeakerIdentity.tone(for: .speaker(0), in: []) == .type)
    }

    @Test("Initials: one letter for one word, the first and the last word for more")
    func initials() {
        #expect(MeetingSpeakerIdentity.initials(name: "Shilpa") == "S")
        #expect(MeetingSpeakerIdentity.initials(name: "shilpa rao") == "SR")
        #expect(MeetingSpeakerIdentity.initials(name: "  Shilpa  K.  Rao ") == "SR")
        #expect(MeetingSpeakerIdentity.initials(name: "Émile") == "É")
        #expect(MeetingSpeakerIdentity.initials(name: "7 of 9") == "79")
        // A word that starts with a mark does not count.
        #expect(MeetingSpeakerIdentity.initials(name: "(Dr) Ada") == "A")
        #expect(MeetingSpeakerIdentity.initials(name: "—") == nil)
        #expect(MeetingSpeakerIdentity.initials(name: "") == nil)
    }

    @Test("Default initials: Me, T for Them, and the number of a numbered speaker")
    func defaultInitials() {
        #expect(MeetingSpeakerIdentity.defaultInitials(for: .me) == "Me")
        #expect(MeetingSpeakerIdentity.defaultInitials(for: .them) == "T")
        #expect(MeetingSpeakerIdentity.defaultInitials(for: .speaker(3)) == "3")
        #expect(MeetingSpeakerIdentity.defaultInitials(for: .speaker(42)) == "42")
        #expect(MeetingSpeakerIdentity.defaultInitials(for: .speaker(100)) == "#")
    }

    @Test("Badges: a named speaker shows the name; a far speaker with no name is marked")
    func badges() {
        let order: [MeetingSpeakerLabel] = [.me, .speaker(1), .speaker(2)]
        let names = MeetingSpeakerNames(names: [.speaker(1): "Priya Shah"])
        let badges = MeetingSpeakerIdentity.badges(order: order, names: names)
        #expect(badges.count == 3)
        #expect(
            badges[.me]
                == MeetingSpeakerBadge(
                    speaker: .me, name: "Me", initials: "Me", tone: .accent, isUnnamed: false))
        #expect(
            badges[.speaker(1)]
                == MeetingSpeakerBadge(
                    speaker: .speaker(1), name: "Priya Shah", initials: "PS", tone: .type,
                    isUnnamed: false))
        #expect(
            badges[.speaker(2)]
                == MeetingSpeakerBadge(
                    speaker: .speaker(2), name: "Speaker 2", initials: "2", tone: .string,
                    isUnnamed: true))
    }

    @Test("Two names with the same first letter get two letters, so the avatars differ")
    func initialsCollision() {
        let order: [MeetingSpeakerLabel] = [.me, .speaker(1), .speaker(2), .speaker(3)]
        let names = MeetingSpeakerNames(
            names: [.speaker(1): "Sam", .speaker(2): "sara", .speaker(3): "Tom"])
        let badges = MeetingSpeakerIdentity.badges(order: order, names: names)
        #expect(badges[.speaker(1)]?.initials == "Sa")
        #expect(badges[.speaker(2)]?.initials == "Sa")
        #expect(badges[.speaker(3)]?.initials == "T")
        // The colour role and the name still tell "Sam" from "sara".
        #expect(badges[.speaker(1)]?.tone != badges[.speaker(2)]?.tone)

        let apart = MeetingSpeakerIdentity.badges(
            order: order,
            names: MeetingSpeakerNames(names: [.speaker(1): "Sam", .speaker(2): "Shilpa"]))
        #expect(apart[.speaker(1)]?.initials == "Sa")
        #expect(apart[.speaker(2)]?.initials == "Sh")
    }

    @Test("A named Me takes initials from the name; a label outside the order gets a badge")
    func namedMeAndMissingLabel() {
        let names = MeetingSpeakerNames(names: [.me: "Vatsal Shah"])
        let me = MeetingSpeakerIdentity.badge(for: .me, in: [.me], names: names)
        #expect(me.initials == "VS")
        #expect(me.tone == .accent)
        #expect(!me.isUnnamed)
        let ghost = MeetingSpeakerIdentity.badge(for: .speaker(4), in: [.me], names: names)
        #expect(ghost.name == "Speaker 4")
        #expect(ghost.initials == "4")
        #expect(ghost.isUnnamed)
    }
}

@Suite("Meeting conversation map")
struct MeetingTimelineTests {
    private func turn(
        _ number: Int, _ speaker: MeetingSpeakerLabel, _ start: Double, _ end: Double,
        isEcho: Bool = false
    ) -> MeetingTurn {
        MeetingTurn(
            id: MeetingTurnID(number), track: speaker == .me ? .me : .them, speaker: speaker,
            start: start, end: end, text: "Line \(number)", isEcho: isEcho)
    }

    @Test("Each slice takes the speaker with the most speech, its density and its first turn")
    func columns() {
        let turns = [
            turn(1, .me, 0, 10),
            turn(2, .speaker(1), 10, 14),
            turn(3, .me, 14, 15),
            turn(4, .speaker(1), 30, 40),
        ]
        let model = MeetingTimeline.model(turns: turns, duration: 40, columnCount: 4)
        #expect(model.duration == 40)
        #expect(model.columns.count == 4)
        #expect(
            model.columns[0]
                == MeetingTimelineColumn(speaker: .me, density: 1, turn: MeetingTurnID(1)))
        #expect(model.columns[1].speaker == .speaker(1))
        #expect(model.columns[1].turn == MeetingTurnID(2))
        #expect(abs(model.columns[1].density - 0.5) < 0.000_1)
        #expect(model.columns[2] == MeetingTimelineColumn(speaker: nil, density: 0, turn: nil))
        #expect(
            model.columns[3]
                == MeetingTimelineColumn(speaker: .speaker(1), density: 1, turn: MeetingTurnID(4)))
        #expect(!model.isEmpty)
    }

    @Test("On a tie the earlier speaker wins; repeated lines do not count")
    func tieAndEcho() {
        let tie = MeetingTimeline.model(
            turns: [turn(1, .speaker(2), 0, 5), turn(2, .me, 5, 10)], duration: 10,
            columnCount: 1)
        #expect(tie.columns[0].speaker == .speaker(2))
        #expect(tie.columns[0].turn == MeetingTurnID(1))

        let echo = MeetingTimeline.model(
            turns: [turn(1, .me, 0, 10, isEcho: true)], duration: 10, columnCount: 2)
        #expect(echo.isEmpty)
        #expect(echo == .empty)
    }

    @Test(
        "The map is as long as the last line when the stored length is shorter, and empty input gives an empty map"
    )
    func lengthAndEmpty() {
        let model = MeetingTimeline.model(
            turns: [turn(1, .me, 90, 100)], duration: 0, columnCount: 10)
        #expect(model.duration == 100)
        #expect(model.columns[9].speaker == .me)
        #expect(model.columns[0].speaker == nil)

        #expect(MeetingTimeline.model(turns: [], duration: 60) == .empty)
        #expect(
            MeetingTimeline.model(turns: [turn(1, .me, 0, 5)], duration: 60, columnCount: 0)
                == .empty)
        #expect(
            MeetingTimeline.model(turns: [turn(1, .me, .nan, 5)], duration: .infinity) == .empty)
    }

    @Test("A one-word line at the very end still shows in the last slice")
    func shortTurnAtTheEnd() {
        let model = MeetingTimeline.model(
            turns: [turn(1, .me, 0, 1), turn(2, .speaker(1), 60, 60)], duration: 60,
            columnCount: 6)
        #expect(model.columns[5].speaker == .speaker(1))
        #expect(model.columns[5].turn == MeetingTurnID(2))
        let inRange = model.columns.allSatisfy { $0.density >= 0 && $0.density <= 1 }
        #expect(inRange)
    }

    @Test("A long meeting keeps the default number of slices")
    func defaultCount() {
        let turns = (0..<4_000).map { index in
            turn(
                index, index.isMultiple(of: 2) ? .me : .speaker(1), Double(index) * 3,
                Double(index) * 3 + 2)
        }
        let model = MeetingTimeline.model(turns: turns, duration: 12_000)
        #expect(model.columns.count == MeetingTimeline.columnCount)
        let allSpoken = model.columns.allSatisfy { $0.speaker != nil && $0.turn != nil }
        #expect(allSpoken)
    }

    @Test("A point maps to a slice, a time and the turn to jump to")
    func pointLookups() {
        let model = MeetingTimeline.model(
            turns: [turn(1, .me, 0, 10), turn(4, .speaker(1), 30, 40)], duration: 40,
            columnCount: 4)
        #expect(MeetingTimeline.columnIndex(atFraction: 0, count: 4) == 0)
        #expect(MeetingTimeline.columnIndex(atFraction: 0.49, count: 4) == 1)
        #expect(MeetingTimeline.columnIndex(atFraction: 1, count: 4) == 3)
        #expect(MeetingTimeline.columnIndex(atFraction: -2, count: 4) == 0)
        #expect(MeetingTimeline.columnIndex(atFraction: .nan, count: 4) == nil)
        #expect(MeetingTimeline.columnIndex(atFraction: 0.5, count: 0) == nil)

        #expect(MeetingTimeline.time(atFraction: 0.25, in: model) == 10)
        #expect(MeetingTimeline.time(atFraction: 7, in: model) == 40)
        #expect(MeetingTimeline.fraction(of: 20, in: model) == 0.5)
        #expect(MeetingTimeline.fraction(of: 400, in: model) == 1)
        #expect(MeetingTimeline.fraction(of: 20, in: .empty) == nil)

        #expect(MeetingTimeline.target(atFraction: 0.1, in: model) == MeetingTurnID(1))
        #expect(MeetingTimeline.target(atFraction: 0.9, in: model) == MeetingTurnID(4))
        // A silent slice goes to the nearest slice with speech; the later
        // one on a tie.
        #expect(MeetingTimeline.target(atFraction: 0.3, in: model) == MeetingTurnID(1))
        #expect(MeetingTimeline.target(atFraction: 0.6, in: model) == MeetingTurnID(4))
        #expect(MeetingTimeline.target(atFraction: 0.5, in: .empty) == nil)
    }

    @Test("The pointer label names the time and the speaker, or says that nobody spoke")
    func hoverLabel() {
        let model = MeetingTimeline.model(
            turns: [turn(1, .me, 0, 10), turn(4, .speaker(1), 30, 40)], duration: 40,
            columnCount: 4)
        let names = MeetingSpeakerNames(names: [.speaker(1): "Shilpa"])
        #expect(MeetingTimeline.hoverLabel(atFraction: 0, in: model, names: names) == "00:00 · Me")
        #expect(
            MeetingTimeline.hoverLabel(atFraction: 0.9, in: model, names: names)
                == "00:36 · Shilpa")
        #expect(
            MeetingTimeline.hoverLabel(atFraction: 0.5, in: model, names: names)
                == "00:20 · No speech")
        #expect(MeetingTimeline.hoverLabel(atFraction: 0.5, in: .empty, names: names) == nil)
    }

    @Test("VoiceOver reads the talk shares of the map")
    func accessibilityValue() {
        let speakers = [
            MeetingSpeakerStats(
                speaker: .speaker(1), speechSeconds: 57, share: 0.57, turnCount: 3, isShown: true),
            MeetingSpeakerStats(
                speaker: .me, speechSeconds: 43, share: 0.43, turnCount: 2, isShown: true),
        ]
        let names = MeetingSpeakerNames(names: [.speaker(1): "Shilpa"])
        #expect(
            MeetingTimeline.accessibilityValue(speakers: speakers, names: names)
                == "Shilpa 57 percent, Me 43 percent")
    }

    @Test("The overview of a meeting carries its conversation map")
    func overviewHasTimeline() {
        let summary = MeetingSummaryRecord(
            id: MeetingID(), title: "Weekly", startDate: Date(timeIntervalSince1970: 0),
            duration: 240, state: .ready)
        let overview = MeetingDetailPresentation.overview(
            document: MeetingDocument(
                summary: summary, turns: [turn(1, .me, 0, 120), turn(2, .speaker(1), 120, 240)]))
        #expect(overview.timeline.duration == 240)
        #expect(overview.timeline.columns.count == MeetingTimeline.columnCount)
        #expect(overview.timeline.columns.first?.speaker == .me)
        #expect(overview.timeline.columns.last?.speaker == .speaker(1))
    }
}

@Suite("Meeting key moments and citation preview")
struct MeetingMomentsTests {
    private let refs: [MeetingTurnID: MeetingTurnRef] = [
        MeetingTurnID(2): MeetingTurnRef(start: 30, speaker: .speaker(1)),
        MeetingTurnID(5): MeetingTurnRef(start: 252, speaker: .me),
        MeetingTurnID(9): MeetingTurnRef(start: 30, speaker: .me),
    ]

    private func notes(
        decisions: [MeetingSummaryItem] = [], actions: [MeetingSummaryItem] = []
    ) -> MeetingSummaryNotes {
        MeetingSummaryNotes(
            title: "Weekly", summaryMarkdown: "", decisions: decisions, actionItems: actions,
            cli: .claudeCode, date: Date(timeIntervalSince1970: 0), textRevision: 1)
    }

    @Test("A moment takes the earliest cited line that the meeting has, and plain text")
    func momentsFromNotes() {
        let moments = MeetingMoments.moments(
            notes: notes(
                decisions: [
                    MeetingSummaryItem(
                        text: "Ship on Friday [t5] .",
                        citations: [MeetingTurnID(5), MeetingTurnID(2)])
                ],
                actions: [
                    MeetingSummaryItem(
                        text: "Send the notes", owner: " Priya ", citations: [MeetingTurnID(77)]),
                    MeetingSummaryItem(text: "Book a room", owner: "  ", citations: []),
                ]),
            refs: refs)
        #expect(moments.map(\.id) == ["decision-0", "action-0", "action-1"])
        #expect(moments[0].text == "Ship on Friday.")
        #expect(moments[0].turn == MeetingTurnID(2))
        #expect(moments[0].time == 30)
        // A cited turn that the meeting does not have gives no time.
        #expect(moments[1].turn == nil)
        #expect(moments[1].time == nil)
        #expect(moments[1].owner == "Priya")
        #expect(moments[2].owner == nil)
    }

    @Test("On the same second the lower turn id wins")
    func sameSecond() {
        let moments = MeetingMoments.moments(
            notes: notes(
                decisions: [
                    MeetingSummaryItem(text: "A", citations: [MeetingTurnID(9), MeetingTurnID(2)])
                ]),
            refs: refs)
        #expect(moments[0].turn == MeetingTurnID(2))
    }

    @Test("The marks of the map are the moments with a time, in time order")
    func timedMoments() {
        let moments = MeetingMoments.moments(
            notes: notes(
                decisions: [
                    MeetingSummaryItem(text: "Late", citations: [MeetingTurnID(5)]),
                    MeetingSummaryItem(text: "No line", citations: []),
                ],
                actions: [
                    MeetingSummaryItem(text: "Early", citations: [MeetingTurnID(2)]),
                    MeetingSummaryItem(text: "Also early", citations: [MeetingTurnID(9)]),
                ]),
            refs: refs)
        let timed = MeetingMoments.timed(moments)
        #expect(timed.map(\.text) == ["Early", "Also early", "Late"])
        #expect(MeetingMoments.timed([]).isEmpty)
    }

    @Test("A decision is a diamond and an action item is a circle; the words differ too")
    func kinds() {
        #expect(MeetingMoment.Kind.decision.symbol != MeetingMoment.Kind.action.symbol)
        #expect(MeetingMoment.Kind.decision.word == "Decision")
        #expect(MeetingMoment.Kind.action.word == "Action item")
    }

    @Test("The help tag and the spoken label of a moment")
    func labels() {
        let moment = MeetingMoment(
            kind: .decision, index: 0, text: "Ship on Friday", owner: nil,
            turn: MeetingTurnID(5), time: 252)
        #expect(MeetingMoments.helpText(moment) == "Decision at 04:12 — Ship on Friday")
        #expect(
            MeetingMoments.accessibilityLabel(moment)
                == "Decision at 4 minutes 12 seconds: Ship on Friday. Show the line")
        let untimed = MeetingMoment(
            kind: .action, index: 1, text: "Book a room", owner: nil, turn: nil, time: nil)
        #expect(MeetingMoments.helpText(untimed) == "Action item — Book a room")
        #expect(MeetingMoments.accessibilityLabel(untimed) == "Action item: Book a room")
    }

    @Test("The preview keeps single spaces and cuts at a word end")
    func preview() {
        #expect(MeetingCitationPreview.collapsed("  We   ship\non  Friday ") == "We ship on Friday")
        #expect(
            MeetingCitationPreview.snippet("We ship on Friday", limit: 100) == "We ship on Friday")
        #expect(MeetingCitationPreview.snippet("We ship on Friday", limit: 10) == "We ship…")
        #expect(MeetingCitationPreview.snippet("Supercalifragilistic", limit: 5) == "Super…")
        #expect(MeetingCitationPreview.snippet("abc", limit: 0) == "abc")
        #expect(MeetingCitationPreview.quote(" We ship. ") == "“We ship.”")
        #expect(MeetingCitationPreview.quote("   ") == nil)
        let long = String(repeating: "word ", count: 100)
        let cut = MeetingCitationPreview.snippet(long)
        #expect(cut.count <= MeetingCitationPreview.maximumLength + 1)
        #expect(cut.hasSuffix("…"))
    }

    @Test("A citation chip carries the speaker, the clock and the name")
    func chipFields() {
        let names = MeetingSpeakerNames(names: [.speaker(1): "Shilpa"])
        let chips = MeetingDetailPresentation.chips(
            for: [MeetingTurnID(2), MeetingTurnID(5), MeetingTurnID(404)], refs: refs, names: names)
        #expect(chips.map(\.speaker) == [.speaker(1), .me])
        #expect(chips.map(\.clock) == ["00:30", "04:12"])
        #expect(chips.map(\.name) == ["Shilpa", "Me"])
        #expect(chips.map(\.label) == ["00:30 Shilpa", "04:12 Me"])
    }
}

@Suite("Meeting live sound lane")
struct MeetingLevelHistoryTests {
    @Test("The lane keeps the newest levels, oldest first, and never more than its size")
    func ring() {
        var history = MeetingLevelHistory(capacity: 3)
        #expect(history.padded == [0, 0, 0])
        history.push(0.2)
        history.push(0.4)
        #expect(history.values == [0.2, 0.4])
        #expect(history.padded == [0, 0.2, 0.4])
        history.push(0.6)
        history.push(0.8)
        #expect(history.values == [0.4, 0.6, 0.8])
        #expect(history.padded == [0.4, 0.6, 0.8])
        history.clear()
        #expect(history.values.isEmpty)
        #expect(history.padded == [0, 0, 0])
    }

    @Test("A level outside 0...1 is clamped; a value that is not a number is silence")
    func clamp() {
        var history = MeetingLevelHistory(capacity: 4)
        history.push(-1)
        history.push(3)
        history.push(.nan)
        history.push(.infinity)
        #expect(history.values == [0, 1, 0, 0])
        #expect(MeetingLevelHistory(capacity: 0).capacity == 1)
        #expect(MeetingLevelHistory().capacity == MeetingLevelHistory.defaultCapacity)
    }

    @Test("The bar height: silence is the smallest bar, full level the tallest, quiet speech shows")
    func barHeight() {
        #expect(MeetingLevelHistory.barHeight(level: 0, maximum: 26, minimum: 2) == 2)
        #expect(MeetingLevelHistory.barHeight(level: 1, maximum: 26, minimum: 2) == 26)
        #expect(MeetingLevelHistory.barHeight(level: 0.25, maximum: 26, minimum: 2) == 14)
        #expect(MeetingLevelHistory.barHeight(level: .nan, maximum: 26, minimum: 2) == 2)
        #expect(MeetingLevelHistory.barHeight(level: 9, maximum: 26, minimum: 2) == 26)
        // A lane lower than the smallest bar never draws outside itself.
        #expect(MeetingLevelHistory.barHeight(level: 1, maximum: 1, minimum: 2) == 1)
    }
}

@Suite("Meeting detail model: map, moments and citation preview")
@MainActor
struct MeetingDetailRedesignModelTests {
    @Test("The model gives each speaker one badge, and a preview only for a loaded line")
    func badgesAndQuote() async throws {
        let fixture = try await MeetingDetailFixture.make(turnCount: 6)
        defer { fixture.remove() }
        let model = fixture.makeModel(runner: nil)
        #expect(model.citationQuote(of: MeetingTurnID(1)) == nil)
        await model.reload()
        #expect(model.badges.keys.count == model.speakerOrder.count)
        #expect(model.badge(for: .me).tone == .accent)
        #expect(model.badge(for: .speaker(1)).isUnnamed)
        #expect(model.citationQuote(of: MeetingTurnID(1)) == "“Line 1”")
        #expect(model.citationQuote(of: MeetingTurnID(999)) == nil)
        #expect(model.overview?.timeline.isEmpty == false)

        #expect(await model.rename(.speaker(1), to: "Priya Shah"))
        #expect(model.badge(for: .speaker(1)).initials == "PS")
        #expect(!model.badge(for: .speaker(1)).isUnnamed)
    }

    @Test("A page that loads later is found by a citation preview")
    func quoteAfterNextPage() async throws {
        let count = MeetingDetailPresentation.pageSize + 5
        let fixture = try await MeetingDetailFixture.make(turnCount: count)
        defer { fixture.remove() }
        let model = fixture.makeModel(runner: nil)
        await model.reload()
        let last = MeetingTurnID(count)
        #expect(model.citationQuote(of: last) == nil)
        #expect(await model.loadMoreTurns())
        #expect(model.citationQuote(of: last) == "“Line \(count)”")
    }

    @Test("The marked time follows the opened line; Command-L raises the focus request")
    func highlightAndFocus() async throws {
        let fixture = try await MeetingDetailFixture.make(turnCount: 6)
        defer { fixture.remove() }
        let model = fixture.makeModel(runner: nil)
        await model.reload()
        #expect(model.highlightedTime == nil)
        #expect(await model.reveal(MeetingTurnID(2)))
        #expect(model.highlightedTime == 20)
        let before = model.askFocusRequest
        model.requestAskFocus()
        #expect(model.askFocusRequest == before + 1)
    }

    @Test("Accept All saves each suggested name, through the same rename as one Accept")
    func acceptAll() async throws {
        let fixture = try await MeetingDetailFixture.make()
        defer { fixture.remove() }
        let runner = FakeMeetingAgentRunner(
            store: fixture.store, behaviour: .answer("", citations: []),
            names: [.speaker(1): "Sam", .speaker(2): "Priya"])
        let model = fixture.makeModel(runner: runner)
        await model.reload()
        model.requestNameSuggestions()
        model.confirmConsent()
        await model.suggestTask?.value
        #expect(model.suggestions.count == 2)
        #expect(try await fixture.store.speakerNames(of: fixture.meeting).isEmpty)

        await model.acceptAllSuggestions()
        #expect(model.suggestions.isEmpty)
        #expect(
            try await fixture.store.speakerNames(of: fixture.meeting)
                == [.speaker(1): "Sam", .speaker(2): "Priya"])
    }
}
