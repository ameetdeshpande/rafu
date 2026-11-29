import Foundation

/// The icon of an agent profile: an SF Symbol name or one emoji, and an
/// optional tint for a symbol.
///
/// This type checks only the SHAPE of a value. It does not know which
/// symbols Rafu offers. The app catalogue (`AgentProfileIconCatalogue`)
/// decides whether a value is one the user may choose. The tint is kept as
/// its storage text (a theme preset name or `#RRGGBB`), because the core
/// target cannot see the app's terminal colour type.
public struct AgentProfileIcon: Codable, Hashable, Sendable {
    public enum Kind: String, Codable, Sendable {
        case symbol
        case emoji
    }

    public let kind: Kind
    public let value: String
    /// `nil`, a preset name (`accent`, `info`, `success`, `warning`, `error`,
    /// `muted`) or `#RRGGBB` with uppercase hex digits. Always `nil` for an
    /// emoji, which keeps its own colours.
    public let tint: String?

    /// The preset tint names, in swatch order.
    public static let tintPresets: [String] = [
        "accent", "info", "success", "warning", "error", "muted",
    ]

    /// The icon of a profile that has none, and the icon that replaces a
    /// value the catalogue does not hold.
    public static let fallback = AgentProfileIcon(
        kind: .symbol, value: "person.crop.circle", tint: nil)!

    public static let maxSymbolBytes = 100
    public static let maxEmojiBytes = 32

    /// Nil when the shape is wrong.
    public init?(kind: Kind, value: String, tint: String? = nil) {
        guard Self.isValid(kind: kind, value: value, tint: tint) else { return nil }
        self.kind = kind
        self.value = value
        self.tint = tint
    }

    /// The same icon with another tint, or nil when the tint is not valid
    /// for this icon (an emoji takes none).
    public func withTint(_ tint: String?) -> AgentProfileIcon? {
        AgentProfileIcon(kind: kind, value: value, tint: tint)
    }

    // MARK: Validation

    public static func isValid(kind: Kind, value: String, tint: String?) -> Bool {
        switch kind {
        case .symbol:
            guard isSymbolName(value) else { return false }
        case .emoji:
            guard isSingleEmoji(value), tint == nil else { return false }
        }
        return tint.map(isTint) ?? true
    }

    /// 1 to 100 bytes: ASCII letters, digits and `.` only.
    public static func isSymbolName(_ text: String) -> Bool {
        !text.isEmpty && text.utf8.count <= maxSymbolBytes
            && text.utf8.allSatisfy { byte in
                (byte >= 0x61 && byte <= 0x7A) || (byte >= 0x41 && byte <= 0x5A)
                    || (byte >= 0x30 && byte <= 0x39) || byte == 0x2E
            }
    }

    /// Exactly one grapheme cluster, at most 32 bytes, not ASCII, and
    /// holding at least one emoji scalar.
    public static func isSingleEmoji(_ text: String) -> Bool {
        guard text.count == 1, text.utf8.count <= maxEmojiBytes else { return false }
        return text.unicodeScalars.contains { $0.properties.isEmoji && !$0.isASCII }
    }

    /// A preset name, or `#RRGGBB` with uppercase hex digits.
    public static func isTint(_ text: String) -> Bool {
        if tintPresets.contains(text) { return true }
        let bytes = Array(text.utf8)
        guard bytes.count == 7, bytes[0] == 0x23 else { return false }
        return bytes.dropFirst().allSatisfy { byte in
            (byte >= 0x30 && byte <= 0x39) || (byte >= 0x41 && byte <= 0x46)
        }
    }

    // MARK: Codable

    private enum CodingKeys: String, CodingKey {
        case kind, value, tint
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let kind = try container.decode(Kind.self, forKey: .kind)
        let value = try container.decode(String.self, forKey: .value)
        let tint = try container.decodeIfPresent(String.self, forKey: .tint)
        guard Self.isValid(kind: kind, value: value, tint: tint) else {
            throw DecodingError.dataCorrupted(
                .init(
                    codingPath: decoder.codingPath,
                    debugDescription: "Not a valid agent profile icon."))
        }
        self.kind = kind
        self.value = value
        self.tint = tint
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(kind, forKey: .kind)
        try container.encode(value, forKey: .value)
        try container.encodeIfPresent(tint, forKey: .tint)
    }
}
