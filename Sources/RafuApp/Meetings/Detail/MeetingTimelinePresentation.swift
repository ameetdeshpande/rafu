import Foundation
import RafuCore

// The pure rules of the conversation map (who spoke when), of the key
// moments of a summary, and of the citation preview. Times, labels and
// turn ids only; the one text here is the short preview of a loaded line.

/// One slice of time of the conversation map.
nonisolated struct MeetingTimelineColumn: Hashable, Sendable {
    /// The speaker with the most speech in the slice. Nil when nobody spoke.
    var speaker: MeetingSpeakerLabel?
    /// 0...1: the part of the slice that has speech.
    var density: Double
    /// The first turn of that speaker in the slice: where a click goes.
    var turn: MeetingTurnID?
}

/// The conversation map of one meeting: a fixed number of slices over the
/// whole length. Made once from the stored turns, away from the main actor.
nonisolated struct MeetingTimelineModel: Hashable, Sendable {
    /// The length of the map in seconds.
    var duration: TimeInterval
    var columns: [MeetingTimelineColumn]

    static let empty = MeetingTimelineModel(duration: 0, columns: [])

    /// True when no slice has speech: the map does not show.
    var isEmpty: Bool { !columns.contains { $0.speaker != nil } }
}

nonisolated enum MeetingTimeline {
    /// The slices of a map. A slice of a one-hour meeting is 30 seconds.
    static let columnCount = 120
    /// A turn counts for at least this many seconds, so a one-word turn
    /// still shows.
    static let minimumTurnSeconds: TimeInterval = 0.05

    /// Cuts the meeting into `columnCount` slices. Each slice takes the
    /// speaker with the most speech in it (the earlier speaker on a tie).
    /// Repeated lines (echo) do not count.
    static func model(
        turns: [MeetingTurn], duration: TimeInterval, columnCount: Int = columnCount
    ) -> MeetingTimelineModel {
        let spoken = turns.filter { !$0.isEcho && $0.start.isFinite && $0.end.isFinite }
        let lastEnd = spoken.map { max($0.end, $0.start) }.max() ?? 0
        let length = max(duration.isFinite ? duration : 0, lastEnd)
        guard columnCount > 0, length > 0, !spoken.isEmpty else { return .empty }

        let slice = length / Double(columnCount)
        var order: [MeetingSpeakerLabel: Int] = [:]
        var seconds = [[MeetingSpeakerLabel: TimeInterval]](repeating: [:], count: columnCount)
        var first = [[MeetingSpeakerLabel: MeetingTurnID]](repeating: [:], count: columnCount)

        for turn in spoken {
            if order[turn.speaker] == nil { order[turn.speaker] = order.count }
            let start = min(max(turn.start, 0), length)
            let end = min(max(turn.end, start + minimumTurnSeconds), length)
            let from = min(Int(start / slice), columnCount - 1)
            let to = min(Int((max(end, start) / slice).rounded(.down)), columnCount - 1)
            for index in from...max(from, to) {
                let lower = Double(index) * slice
                let overlap = min(end, lower + slice) - max(start, lower)
                // A turn that ends at the very end of the meeting has no
                // overlap with a slice after it; it still counts in its
                // own first slice.
                let counted = index == from ? max(overlap, minimumTurnSeconds) : overlap
                guard counted > 0 else { continue }
                seconds[index][turn.speaker, default: 0] += counted
                if first[index][turn.speaker] == nil { first[index][turn.speaker] = turn.id }
            }
        }

        let columns = (0..<columnCount).map { index -> MeetingTimelineColumn in
            let entries = seconds[index]
            guard
                let top = entries.max(by: { lhs, rhs in
                    if lhs.value != rhs.value { return lhs.value < rhs.value }
                    return (order[lhs.key] ?? 0) > (order[rhs.key] ?? 0)
                })
            else { return MeetingTimelineColumn(speaker: nil, density: 0, turn: nil) }
            let total = entries.values.reduce(0, +)
            return MeetingTimelineColumn(
                speaker: top.key, density: min(max(total / slice, 0), 1),
                turn: first[index][top.key])
        }
        return MeetingTimelineModel(duration: length, columns: columns)
    }

    /// The slice under a point, where 0 is the left end of the map and 1 the
    /// right end. Nil for an empty map.
    static func columnIndex(atFraction fraction: Double, count: Int) -> Int? {
        guard count > 0, fraction.isFinite else { return nil }
        return min(max(Int(fraction * Double(count)), 0), count - 1)
    }

    /// The second at a point of the map.
    static func time(atFraction fraction: Double, in model: MeetingTimelineModel) -> TimeInterval {
        guard fraction.isFinite else { return 0 }
        return min(max(fraction, 0), 1) * model.duration
    }

    /// 0...1: where a second is on the map. Nil for an empty map.
    static func fraction(of time: TimeInterval, in model: MeetingTimelineModel) -> Double? {
        guard model.duration > 0, time.isFinite else { return nil }
        return min(max(time / model.duration, 0), 1)
    }

    /// The turn a click goes to: the turn of the slice under the point, or
    /// of the nearest slice with speech (the later one on a tie, as a reader
    /// goes on from a pause).
    static func target(atFraction fraction: Double, in model: MeetingTimelineModel)
        -> MeetingTurnID?
    {
        guard let index = columnIndex(atFraction: fraction, count: model.columns.count) else {
            return nil
        }
        for distance in 0..<model.columns.count {
            let later = index + distance
            if later < model.columns.count, let turn = model.columns[later].turn { return turn }
            let earlier = index - distance
            if earlier >= 0, let turn = model.columns[earlier].turn { return turn }
        }
        return nil
    }

    /// "12:04 · Shilpa", or "12:04 · No speech" for a silent slice.
    static func hoverLabel(
        atFraction fraction: Double, in model: MeetingTimelineModel, names: MeetingSpeakerNames
    ) -> String? {
        guard let index = columnIndex(atFraction: fraction, count: model.columns.count) else {
            return nil
        }
        let clock = MeetingsFormat.clock(time(atFraction: fraction, in: model))
        guard let speaker = model.columns[index].speaker else { return "\(clock) · No speech" }
        return "\(clock) · \(names.displayName(for: speaker))"
    }

    /// "Shilpa 57 percent, Me 43 percent": what VoiceOver reads for the map.
    static func accessibilityValue(speakers: [MeetingSpeakerStats], names: MeetingSpeakerNames)
        -> String
    {
        speakers
            .map {
                "\(names.displayName(for: $0.speaker)) \(MeetingsFormat.spokenPercent($0.share))"
            }
            .joined(separator: ", ")
    }
}

// MARK: - Key moments

/// One decision or action item of the summary, with the time of the line
/// that it cites.
nonisolated struct MeetingMoment: Hashable, Sendable, Identifiable {
    enum Kind: String, Hashable, Sendable {
        case decision
        case action

        /// "Decision" or "Action item".
        var word: String {
            switch self {
            case .decision: "Decision"
            case .action: "Action item"
            }
        }

        /// A diamond for a decision and a circle for an action item, so the
        /// two are never told apart by colour alone.
        var symbol: String {
            switch self {
            case .decision: "diamond.fill"
            case .action: "circle.fill"
            }
        }
    }

    var kind: Kind
    /// The position in its list of the summary.
    var index: Int
    /// The text with no citation marks.
    var text: String
    var owner: String?
    /// The earliest cited turn that the meeting has. Nil when there is none.
    var turn: MeetingTurnID?
    var time: TimeInterval?

    var id: String { "\(kind.rawValue)-\(index)" }
}

nonisolated enum MeetingMoments {
    /// The longest text of a moment in a help tag.
    static let maximumTextLength = 160

    /// The decisions, then the action items, each in its own order. A moment
    /// takes the earliest of its cited turns that the meeting has.
    static func moments(notes: MeetingSummaryNotes, refs: [MeetingTurnID: MeetingTurnRef])
        -> [MeetingMoment]
    {
        func make(_ items: [MeetingSummaryItem], _ kind: MeetingMoment.Kind) -> [MeetingMoment] {
            var result: [MeetingMoment] = []
            for (index, item) in items.enumerated() {
                // The earliest cited turn that the meeting has; the lower
                // turn id on the same second.
                var turn: MeetingTurnID?
                var time: TimeInterval?
                for id in item.citations {
                    guard let start = refs[id]?.start else { continue }
                    if let known = time, let knownTurn = turn {
                        let isEarlier = start < known || (start == known && id < knownTurn)
                        if !isEarlier { continue }
                    }
                    turn = id
                    time = start
                }
                let owner = item.owner?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                result.append(
                    MeetingMoment(
                        kind: kind, index: index, text: plainText(item.text),
                        owner: owner.isEmpty ? nil : owner, turn: turn, time: time))
            }
            return result
        }
        return make(notes.decisions, .decision) + make(notes.actionItems, .action)
    }

    /// The moments with a time, in time order: the marks of the map.
    static func timed(_ moments: [MeetingMoment]) -> [MeetingMoment] {
        moments
            .enumerated()
            .filter { $0.element.time != nil && $0.element.turn != nil }
            .sorted { lhs, rhs in
                let left = lhs.element.time ?? 0
                let right = rhs.element.time ?? 0
                return left != right ? left < right : lhs.offset < rhs.offset
            }
            .map(\.element)
    }

    /// The text of an item with each citation mark taken out and the spaces
    /// made single.
    static func plainText(_ text: String) -> String {
        var result = ""
        for case .text(let part) in MeetingDetailPresentation.answerSegments(
            text: text, verified: [])
        {
            result += part
        }
        return MeetingCitationPreview.collapsed(result)
            .replacingOccurrences(of: " .", with: ".")
            .replacingOccurrences(of: " ,", with: ",")
    }

    /// "Decision at 04:12 — Ship on Friday" (a help tag).
    static func helpText(_ moment: MeetingMoment) -> String {
        let text = MeetingCitationPreview.snippet(moment.text, limit: maximumTextLength)
        guard let time = moment.time else { return "\(moment.kind.word) — \(text)" }
        return "\(moment.kind.word) at \(MeetingsFormat.clock(time)) — \(text)"
    }

    /// "Decision at 4 minutes 12 seconds: Ship on Friday. Show the line".
    static func accessibilityLabel(_ moment: MeetingMoment) -> String {
        let text = MeetingCitationPreview.snippet(moment.text, limit: maximumTextLength)
        guard let time = moment.time else { return "\(moment.kind.word): \(text)" }
        return
            "\(moment.kind.word) at \(MeetingsFormat.spokenDuration(time)): \(text). Show the line"
    }
}

// MARK: - Citation preview

/// The first words of a cited line, for the help tag of a citation chip.
nonisolated enum MeetingCitationPreview {
    static let maximumLength = 140

    /// The text with each run of spaces and line ends as one space.
    static func collapsed(_ text: String) -> String {
        text.split(whereSeparator: \.isWhitespace).joined(separator: " ")
    }

    /// At most `limit` characters, cut at a word end, with "…" when cut.
    static func snippet(_ text: String, limit: Int = maximumLength) -> String {
        let clean = collapsed(text)
        guard limit > 0, clean.count > limit else { return clean }
        let head = clean.prefix(limit)
        if let space = head.lastIndex(of: " "), space > head.startIndex {
            return String(head[..<space]) + "…"
        }
        return String(head) + "…"
    }

    /// "“We ship on Friday.”": the help tag of a chip whose line is loaded.
    /// Nil for an empty line.
    static func quote(_ text: String) -> String? {
        let cut = snippet(text)
        return cut.isEmpty ? nil : "“\(cut)”"
    }
}
