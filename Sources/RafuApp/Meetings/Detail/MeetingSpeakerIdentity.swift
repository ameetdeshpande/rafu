import Foundation
import RafuCore

/// The colour role of one speaker. The view turns a role into a colour of
/// the theme, so each theme restyles the speakers. A role never stands
/// alone: the initials and the name always go with it.
nonisolated enum MeetingSpeakerTone: Int, Hashable, Sendable, CaseIterable {
    /// "Me": the accent of the theme.
    case accent
    case type
    case string
    case keyword
    case function
    case number

    /// The roles of the far speakers, in the order of their first turn.
    static let farTones: [MeetingSpeakerTone] = [.type, .string, .keyword, .function, .number]

    /// The syntax token of the theme that gives the colour. Each bundled
    /// theme has these five tokens, and they are made to read on the editor
    /// background and to differ from each other. Nil for the accent.
    var syntaxKey: String? {
        switch self {
        case .accent: nil
        case .type: "type"
        case .string: "string"
        case .keyword: "keyword"
        case .function: "function"
        case .number: "number"
        }
    }
}

/// What the interface shows for one speaker in every place: the name, the
/// initials of the avatar and the colour role.
nonisolated struct MeetingSpeakerBadge: Hashable, Sendable, Identifiable {
    var speaker: MeetingSpeakerLabel
    /// The confirmed name, else "Me", "Them" or "Speaker 2".
    var name: String
    /// One or two characters for the avatar.
    var initials: String
    var tone: MeetingSpeakerTone
    /// A far speaker with no confirmed name: the avatar has a dashed edge.
    var isUnnamed: Bool

    var id: MeetingSpeakerLabel { speaker }
}

/// The identity rules of the speakers. Pure: the tests cover each rule.
nonisolated enum MeetingSpeakerIdentity {
    /// The colour role of a speaker. "Me" is always the accent. A far
    /// speaker takes the next role in the order of the first turns, and the
    /// roles repeat after five speakers.
    static func tone(for label: MeetingSpeakerLabel, in order: [MeetingSpeakerLabel])
        -> MeetingSpeakerTone
    {
        if label == .me { return .accent }
        let far = order.filter { $0 != .me }
        if let index = far.firstIndex(of: label) {
            return MeetingSpeakerTone.farTones[index % MeetingSpeakerTone.farTones.count]
        }
        // A label with no turn in the overview (the overview is not loaded
        // yet): a stable role from the label alone.
        switch label {
        case .me: return .accent
        case .them: return MeetingSpeakerTone.farTones[0]
        case .speaker(let number):
            let count = MeetingSpeakerTone.farTones.count
            return MeetingSpeakerTone.farTones[((max(number, 1) - 1) % count + count) % count]
        }
    }

    /// The badge of each speaker in `order`. Two speakers never share the
    /// same initials when two letters of the first name can tell them apart.
    static func badges(order: [MeetingSpeakerLabel], names: MeetingSpeakerNames)
        -> [MeetingSpeakerLabel: MeetingSpeakerBadge]
    {
        var result: [MeetingSpeakerLabel: MeetingSpeakerBadge] = [:]
        var byInitials: [String: [MeetingSpeakerLabel]] = [:]
        for label in order where result[label] == nil {
            let badge = plainBadge(for: label, in: order, names: names)
            result[label] = badge
            byInitials[badge.initials, default: []].append(label)
        }
        for (_, labels) in byInitials where labels.count > 1 {
            for label in labels {
                guard let confirmed = names.name(for: label),
                    let longer = longInitials(name: confirmed)
                else { continue }
                result[label]?.initials = longer
            }
        }
        return result
    }

    /// The badge of one speaker. A label that is not in `order` still gets
    /// a badge, so a view never has to handle a missing one.
    static func badge(
        for label: MeetingSpeakerLabel, in order: [MeetingSpeakerLabel],
        names: MeetingSpeakerNames
    ) -> MeetingSpeakerBadge {
        badges(order: order, names: names)[label]
            ?? plainBadge(for: label, in: order, names: names)
    }

    private static func plainBadge(
        for label: MeetingSpeakerLabel, in order: [MeetingSpeakerLabel],
        names: MeetingSpeakerNames
    ) -> MeetingSpeakerBadge {
        let confirmed = names.name(for: label)
        return MeetingSpeakerBadge(
            speaker: label,
            name: names.displayName(for: label),
            initials: confirmed.flatMap(initials(name:)) ?? defaultInitials(for: label),
            tone: tone(for: label, in: order),
            isUnnamed: label != .me && confirmed == nil)
    }

    /// "Me", "T" for "Them", and the number for "Speaker 3" ("#" above 99).
    static func defaultInitials(for label: MeetingSpeakerLabel) -> String {
        switch label {
        case .me: "Me"
        case .them: "T"
        case .speaker(let number): (0...99).contains(number) ? "\(number)" : "#"
        }
    }

    /// "S" for "Shilpa", "SR" for "Shilpa Rao", "SR" for "Shilpa K. Rao".
    /// Nil when the name has no letter and no digit.
    static func initials(name: String) -> String? {
        let words = initialWords(name)
        guard let first = words.first?.first else { return nil }
        if words.count > 1, let last = words.last?.first {
            return (String(first) + String(last)).uppercased()
        }
        return String(first).uppercased()
    }

    /// "Sh" for "Shilpa": the two-character form that tells "Sam" from
    /// "Sara". Nil for a name with more than one word (it has two initials
    /// already) or with one character.
    static func longInitials(name: String) -> String? {
        let words = initialWords(name)
        guard words.count == 1, let word = words.first, word.count >= 2 else { return nil }
        let pair = word.prefix(2)
        return pair.prefix(1).uppercased() + pair.dropFirst().lowercased()
    }

    /// The words of a name that start with a letter or a digit.
    private static func initialWords(_ name: String) -> [Substring] {
        name.split(whereSeparator: \.isWhitespace).filter { word in
            guard let first = word.first else { return false }
            return first.isLetter || first.isNumber
        }
    }
}
