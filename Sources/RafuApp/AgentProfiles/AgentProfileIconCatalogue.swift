import Foundation
import RafuCore

/// The icons the picker offers: SF Symbols and emoji, each with a name, a
/// category and keywords, read from two bundled files
/// (`Resources/ProfileIcons/symbols.json` and `emoji.json`).
///
/// The catalogue is the guard for the rule "a value outside the catalogue is
/// refused": `contains` and `validated` are the only way a caller should turn
/// stored or typed text into an icon it draws.
nonisolated struct AgentProfileIconCatalogue: Sendable {
    struct Entry: Codable, Hashable, Identifiable, Sendable {
        let id: String
        let name: String
        let category: String
        /// The symbol name, or the emoji.
        let value: String
        let keywords: [String]
    }

    enum DecodeError: Error, Equatable, Sendable {
        case tooLarge
        case unsupportedVersion
        case tooManyEntries
        case invalidEntry
        case duplicate
    }

    static let maxFileBytes = 256 * 1_024
    static let maxEntries = 1_000
    static let maxResults = 240
    private static let folder = "ProfileIcons"

    let symbols: [Entry]
    let emoji: [Entry]

    private let symbolSearch: CanvasIconSearchIndex
    private let emojiSearch: CanvasIconSearchIndex
    private let symbolByValue: [String: Entry]
    private let emojiByValue: [String: Entry]
    private let symbolByID: [String: Entry]
    private let emojiByID: [String: Entry]
    private let symbolCategories: [String]
    private let emojiCategories: [String]

    /// The search indexes are built here, once. A view never builds one.
    init(symbols: [Entry], emoji: [Entry]) {
        self.symbols = symbols
        self.emoji = emoji
        symbolSearch = Self.index(symbols, id: "profile-symbols")
        emojiSearch = Self.index(emoji, id: "profile-emoji")
        symbolByValue = Dictionary(
            symbols.map { ($0.value, $0) }, uniquingKeysWith: { first, _ in first })
        emojiByValue = Dictionary(
            emoji.map { ($0.value, $0) }, uniquingKeysWith: { first, _ in first })
        symbolByID = Dictionary(
            symbols.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        emojiByID = Dictionary(emoji.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        symbolCategories = Self.categories(of: symbols)
        emojiCategories = Self.categories(of: emoji)
    }

    static let empty = AgentProfileIconCatalogue(symbols: [], emoji: [])

    // MARK: Loading

    private struct File: Decodable {
        let version: Int
        let entries: [Entry]
    }

    /// One data file. Throws for a file that is too large, has another
    /// version, holds too many entries, repeats an id or a value, or holds
    /// an entry that is not a valid icon of this kind.
    static func decode(_ data: Data, kind: AgentProfileIcon.Kind) throws -> [Entry] {
        guard data.count <= maxFileBytes else { throw DecodeError.tooLarge }
        let file = try JSONDecoder().decode(File.self, from: data)
        guard file.version == 1 else { throw DecodeError.unsupportedVersion }
        guard file.entries.count <= maxEntries else { throw DecodeError.tooManyEntries }
        var ids = Set<String>()
        var values = Set<String>()
        for entry in file.entries {
            guard CanvasDiagramText.isIdentifier(entry.id),
                CanvasDiagramText.isValid(entry.name, allowsEmpty: false),
                CanvasDiagramText.isValid(entry.category, allowsEmpty: false),
                entry.keywords.count <= CanvasDiagramLimits.keywordsPerIcon,
                entry.keywords.allSatisfy({ $0.utf8.count <= CanvasDiagramLimits.keywordBytes }),
                AgentProfileIcon.isValid(kind: kind, value: entry.value, tint: nil)
            else { throw DecodeError.invalidEntry }
            guard ids.insert(entry.id).inserted, values.insert(entry.value).inserted else {
                throw DecodeError.duplicate
            }
        }
        return file.entries
    }

    /// Both files from `bundle`. A missing or bad file gives an empty list
    /// for that kind, never a crash.
    static func load(bundle: Bundle) -> AgentProfileIconCatalogue {
        AgentProfileIconCatalogue(
            symbols: entries(in: bundle, file: "symbols", kind: .symbol),
            emoji: entries(in: bundle, file: "emoji", kind: .emoji))
    }

    /// Read once, from Rafu's resource bundle.
    @MainActor static let bundled = load(bundle: .rafuResources)

    private static func entries(
        in bundle: Bundle, file: String, kind: AgentProfileIcon.Kind
    ) -> [Entry] {
        guard
            let url = bundle.url(forResource: file, withExtension: "json", subdirectory: folder),
            let data = try? Data(contentsOf: url),
            let entries = try? decode(data, kind: kind)
        else { return [] }
        return entries
    }

    // MARK: Lookup

    func entries(_ kind: AgentProfileIcon.Kind) -> [Entry] {
        switch kind {
        case .symbol: symbols
        case .emoji: emoji
        }
    }

    /// Categories in first-appearance order.
    func categories(for kind: AgentProfileIcon.Kind) -> [String] {
        switch kind {
        case .symbol: symbolCategories
        case .emoji: emojiCategories
        }
    }

    func entries(kind: AgentProfileIcon.Kind, category: String) -> [Entry] {
        entries(kind).filter { $0.category == category }
    }

    /// The entry of `icon`; the tint plays no part.
    func entry(for icon: AgentProfileIcon) -> Entry? {
        switch icon.kind {
        case .symbol: symbolByValue[icon.value]
        case .emoji: emojiByValue[icon.value]
        }
    }

    /// True when the catalogue holds the kind and value of `icon`.
    func contains(_ icon: AgentProfileIcon) -> Bool {
        entry(for: icon) != nil
    }

    /// `icon` when the catalogue holds it, else `.fallback`.
    func validated(_ icon: AgentProfileIcon?) -> AgentProfileIcon {
        guard let icon, contains(icon) else { return .fallback }
        return icon
    }

    /// The icon for one of this catalogue's entries.
    func icon(
        for entry: Entry, kind: AgentProfileIcon.Kind, tint: String? = nil
    ) -> AgentProfileIcon? {
        AgentProfileIcon(kind: kind, value: entry.value, tint: kind == .emoji ? nil : tint)
    }

    // MARK: Search

    /// Entries of `kind` that match every word of `query` (name, keyword or
    /// category), best first. An empty query lists the kind in file order.
    func search(
        _ query: String, kind: AgentProfileIcon.Kind,
        limit: Int = AgentProfileIconCatalogue.maxResults
    ) -> [Entry] {
        let index = kind == .symbol ? symbolSearch : emojiSearch
        let byID = kind == .symbol ? symbolByID : emojiByID
        return index.search(query, limit: limit).compactMap { byID[$0.entry.id] }
    }

    // MARK: Helpers

    private static func index(_ entries: [Entry], id: String) -> CanvasIconSearchIndex {
        let pack = CanvasIconPack(
            id: id, name: id, vendor: .common,
            entries: entries.map {
                CanvasIconPackEntry(
                    id: $0.id, name: $0.name, category: $0.category, keywords: $0.keywords,
                    symbol: $0.value)
            })
        return CanvasIconSearchIndex(packs: [pack])
    }

    private static func categories(of entries: [Entry]) -> [String] {
        var seen = Set<String>()
        return entries.compactMap { seen.insert($0.category).inserted ? $0.category : nil }
    }
}

// MARK: - Tint

extension AgentProfileIcon {
    /// The terminal colour type of the stored tint text.
    var sessionColor: TerminalSessionColor? {
        tint.flatMap { TerminalSessionColor(storageValue: $0) }
    }

    /// The same icon with a colour, or nil when this icon takes none (an
    /// emoji). Named apart from `withTint(_:)` so that `withTint(nil)` stays
    /// unambiguous.
    func withSessionColor(_ colour: TerminalSessionColor?) -> AgentProfileIcon? {
        withTint(colour?.storageValue)
    }
}

// MARK: - Recents

/// The last icons the user chose, newest first, kept in `UserDefaults`.
/// A recent keeps the symbol or emoji only, not its colour: the colour row
/// decides the colour when a recent is chosen again.
struct AgentProfileIconRecents {
    static let key = "agentProfiles.recentIcons"
    /// Kept for each kind.
    static let limit = 8

    static let standard = AgentProfileIconRecents(defaults: .standard)

    let defaults: UserDefaults

    /// Newest first, without an icon that `catalogue` does not hold.
    func load(in catalogue: AgentProfileIconCatalogue) -> [AgentProfileIcon] {
        stored().filter { catalogue.contains($0) }
    }

    func record(_ icon: AgentProfileIcon) {
        guard let plain = icon.withTint(nil) else { return }
        var list = stored().filter { !($0.kind == plain.kind && $0.value == plain.value) }
        list.insert(plain, at: 0)
        var kept: [AgentProfileIcon] = []
        var counts: [AgentProfileIcon.Kind: Int] = [:]
        for item in list {
            let count = counts[item.kind, default: 0]
            guard count < Self.limit else { continue }
            counts[item.kind] = count + 1
            kept.append(item)
        }
        guard let data = try? JSONEncoder().encode(kept) else { return }
        defaults.set(data, forKey: Self.key)
    }

    func clear() {
        defaults.removeObject(forKey: Self.key)
    }

    /// A bad stored value gives an empty list; nothing here can crash.
    private func stored() -> [AgentProfileIcon] {
        guard let data = defaults.data(forKey: Self.key),
            let list = try? JSONDecoder().decode([AgentProfileIcon].self, from: data)
        else { return [] }
        return list
    }
}
