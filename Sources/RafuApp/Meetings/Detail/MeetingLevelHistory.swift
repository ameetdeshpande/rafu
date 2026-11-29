import Foundation

/// The last levels of one track, for the live sound lane. A fixed size, so
/// a long recording keeps the same small memory. Levels only: no audio.
nonisolated struct MeetingLevelHistory: Hashable, Sendable {
    /// The bars of one lane.
    static let defaultCapacity = 64

    let capacity: Int
    /// The kept levels, 0...1, oldest first. Never more than `capacity`.
    private(set) var values: [Double] = []

    init(capacity: Int = defaultCapacity) {
        self.capacity = max(1, capacity)
        values.reserveCapacity(self.capacity)
    }

    /// Adds the newest level and drops the oldest one when the lane is full.
    /// A value that is not a number counts as silence.
    mutating func push(_ level: Double) {
        let clamped = level.isFinite ? min(max(level, 0), 1) : 0
        if values.count == capacity { values.removeFirst() }
        values.append(clamped)
    }

    mutating func clear() {
        values.removeAll(keepingCapacity: true)
    }

    /// Exactly `capacity` levels, oldest first, with silence in front until
    /// the lane is full: the newest level is always the last bar.
    var padded: [Double] {
        [Double](repeating: 0, count: capacity - values.count) + values
    }

    /// The height of one bar. A square root curve, so quiet speech still
    /// shows; silence keeps the smallest height.
    static func barHeight(level: Double, maximum: Double, minimum: Double) -> Double {
        let clamped = level.isFinite ? min(max(level, 0), 1) : 0
        let low = min(minimum, maximum)
        return low + (maximum - low) * clamped.squareRoot()
    }
}
