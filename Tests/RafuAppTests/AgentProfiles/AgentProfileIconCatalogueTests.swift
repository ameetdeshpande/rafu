import AppKit
import Foundation
import RafuCore
import Testing

@testable import RafuApp

@MainActor
@Suite("Agent profile icon catalogue")
struct AgentProfileIconCatalogueTests {
    static let symbolCategories = [
        "People", "Work", "Home", "Places", "Nature", "Objects", "Technology", "Science",
        "Travel", "Shapes",
    ]

    private func file(version: Int = 1, entries: [String]) -> Data {
        Data(#"{"version": \#(version), "entries": [\#(entries.joined(separator: ","))]}"#.utf8)
    }

    private func entryJSON(
        id: String, value: String, name: String = "Name", category: String = "Cat"
    ) -> String {
        #"{"id":"\#(id)","name":"\#(name)","category":"\#(category)","value":"\#(value)","keywords":["k"]}"#
    }

    // MARK: The bundled files

    @Test("Both bundled files load, with the planned size and categories")
    func bundledLoads() {
        let catalogue = AgentProfileIconCatalogue.bundled
        #expect(catalogue.symbols.count >= 200)
        #expect(catalogue.emoji.count >= 150)
        #expect(catalogue.categories(for: .symbol) == Self.symbolCategories)
        #expect(catalogue.categories(for: .emoji).count >= 5)
    }

    @Test("Ids and values are unique in each file")
    func unique() {
        let catalogue = AgentProfileIconCatalogue.bundled
        for entries in [catalogue.symbols, catalogue.emoji] {
            #expect(Set(entries.map(\.id)).count == entries.count)
            #expect(Set(entries.map(\.value)).count == entries.count)
        }
    }

    @Test("Each symbol name loads on this system")
    func symbolsLoad() {
        for entry in AgentProfileIconCatalogue.bundled.symbols {
            #expect(
                NSImage(systemSymbolName: entry.value, accessibilityDescription: nil) != nil,
                "\(entry.value)")
        }
    }

    @Test("Each emoji is one grapheme")
    func emojiAreSingle() {
        for entry in AgentProfileIconCatalogue.bundled.emoji {
            #expect(entry.value.count == 1, "\(entry.name)")
            #expect(AgentProfileIcon(kind: .emoji, value: entry.value) != nil, "\(entry.name)")
        }
    }

    @Test("Each entry has a name, a category and at most 24 keywords")
    func entryShape() {
        let catalogue = AgentProfileIconCatalogue.bundled
        for entry in catalogue.symbols + catalogue.emoji {
            #expect(!entry.name.isEmpty && !entry.category.isEmpty)
            #expect(entry.keywords.count <= 24)
            #expect(entry.keywords.allSatisfy { $0 == $0.lowercased() })
        }
    }

    // MARK: Membership

    @Test("contains is true for each entry and false for a real symbol outside the list")
    func contains() throws {
        let catalogue = AgentProfileIconCatalogue.bundled
        for entry in catalogue.symbols {
            let icon = try #require(AgentProfileIcon(kind: .symbol, value: entry.value))
            #expect(catalogue.contains(icon))
        }
        for entry in catalogue.emoji {
            let icon = try #require(AgentProfileIcon(kind: .emoji, value: entry.value))
            #expect(catalogue.contains(icon))
        }
        let outside = try #require(AgentProfileIcon(kind: .symbol, value: "trash"))
        #expect(NSImage(systemSymbolName: "trash", accessibilityDescription: nil) != nil)
        #expect(!catalogue.contains(outside))
        // A symbol name is not an emoji entry, and the reverse.
        let wrongKind = try #require(AgentProfileIcon(kind: .emoji, value: "🦤"))
        #expect(!catalogue.contains(wrongKind))
    }

    @Test("contains ignores the tint")
    func containsIgnoresTint() throws {
        let catalogue = AgentProfileIconCatalogue.bundled
        let entry = try #require(catalogue.symbols.first)
        let tinted = try #require(
            AgentProfileIcon(kind: .symbol, value: entry.value, tint: "error"))
        #expect(catalogue.contains(tinted))
        #expect(catalogue.entry(for: tinted) == entry)
    }

    @Test("validated gives the fallback for a value outside the catalogue")
    func validated() throws {
        let catalogue = AgentProfileIconCatalogue.bundled
        let outside = try #require(AgentProfileIcon(kind: .symbol, value: "trash"))
        #expect(catalogue.validated(outside) == .fallback)
        #expect(catalogue.validated(nil) == .fallback)
        let entry = try #require(catalogue.symbols.first)
        let inside = try #require(AgentProfileIcon(kind: .symbol, value: entry.value))
        #expect(catalogue.validated(inside) == inside)
    }

    @Test("The fallback symbol is one this system can draw")
    func fallbackLoads() {
        #expect(
            NSImage(
                systemSymbolName: AgentProfileIcon.fallback.value, accessibilityDescription: nil)
                != nil)
        #expect(
            AgentProfileSymbolAvailability.resolved("no.such.symbol.name") == "person.crop.circle")
        #expect(AgentProfileSymbolAvailability.resolved("star.fill") == "star.fill")
    }

    // MARK: Search

    @Test("Search finds an entry by a name word, a keyword and a category word")
    func search() throws {
        let catalogue = AgentProfileIconCatalogue.bundled
        #expect(catalogue.search("briefcase", kind: .symbol).first?.value == "briefcase.fill")
        // "invite" is a keyword of "Add Person", not a word of its name.
        #expect(
            catalogue.search("invite", kind: .symbol).map(\.value).contains("person.badge.plus"))
        let technology = catalogue.search("technology", kind: .symbol)
        #expect(!technology.isEmpty)
        #expect(technology.allSatisfy { $0.category == "Technology" })
        #expect(catalogue.search("rocket", kind: .emoji).first?.value == "🚀")
        #expect(catalogue.search("zzzqxj", kind: .symbol).isEmpty)
        #expect(catalogue.search("zzzqxj", kind: .emoji).isEmpty)
    }

    @Test("Search is bounded, and an empty query lists the kind in file order")
    func searchBounds() {
        let catalogue = AgentProfileIconCatalogue.bundled
        #expect(catalogue.search("", kind: .symbol, limit: 5).count == 5)
        #expect(
            catalogue.search("", kind: .symbol, limit: 5).map(\.id)
                == catalogue.symbols.prefix(5).map(\.id))
        #expect(catalogue.search("e", kind: .symbol).count <= AgentProfileIconCatalogue.maxResults)
    }

    // MARK: Decoding

    @Test("decode accepts a valid file")
    func decodeValid() throws {
        let data = file(entries: [
            entryJSON(id: "a", value: "star.fill"), entryJSON(id: "b", value: "bolt.fill"),
        ])
        #expect(try AgentProfileIconCatalogue.decode(data, kind: .symbol).count == 2)
    }

    @Test("decode refuses a file over the size bound")
    func decodeTooLarge() {
        let padding = String(repeating: " ", count: AgentProfileIconCatalogue.maxFileBytes)
        let data = Data((#"{"version": 1, "entries": []}"# + padding).utf8)
        #expect(throws: AgentProfileIconCatalogue.DecodeError.tooLarge) {
            try AgentProfileIconCatalogue.decode(data, kind: .symbol)
        }
    }

    @Test("decode refuses another version")
    func decodeVersion() {
        #expect(throws: AgentProfileIconCatalogue.DecodeError.unsupportedVersion) {
            try AgentProfileIconCatalogue.decode(file(version: 2, entries: []), kind: .symbol)
        }
    }

    @Test("decode refuses a duplicate id and a duplicate value")
    func decodeDuplicates() {
        let sameID = file(entries: [
            entryJSON(id: "a", value: "star.fill"), entryJSON(id: "a", value: "bolt.fill"),
        ])
        let sameValue = file(entries: [
            entryJSON(id: "a", value: "star.fill"), entryJSON(id: "b", value: "star.fill"),
        ])
        for data in [sameID, sameValue] {
            #expect(throws: AgentProfileIconCatalogue.DecodeError.duplicate) {
                try AgentProfileIconCatalogue.decode(data, kind: .symbol)
            }
        }
    }

    @Test("decode refuses a bad entry")
    func decodeBadEntry() {
        let bad = [
            entryJSON(id: "A", value: "star.fill"),
            entryJSON(id: "a", value: "star fill"),
            entryJSON(id: "a", value: "star.fill", name: " "),
            entryJSON(id: "a", value: "star.fill", category: ""),
        ]
        for json in bad {
            #expect(throws: AgentProfileIconCatalogue.DecodeError.invalidEntry) {
                try AgentProfileIconCatalogue.decode(file(entries: [json]), kind: .symbol)
            }
        }
        // An emoji file refuses a symbol name, and the reverse.
        #expect(throws: AgentProfileIconCatalogue.DecodeError.invalidEntry) {
            try AgentProfileIconCatalogue.decode(
                file(entries: [entryJSON(id: "a", value: "star.fill")]), kind: .emoji)
        }
        #expect(throws: AgentProfileIconCatalogue.DecodeError.invalidEntry) {
            try AgentProfileIconCatalogue.decode(
                file(entries: [entryJSON(id: "a", value: "😀")]), kind: .symbol)
        }
    }

    @Test("decode refuses too many entries")
    func decodeTooMany() {
        let entries = (0...AgentProfileIconCatalogue.maxEntries).map {
            entryJSON(id: "e\($0)", value: "s\($0)")
        }
        // 1,001 short entries stay under the size bound.
        let data = file(entries: entries)
        #expect(data.count <= AgentProfileIconCatalogue.maxFileBytes)
        #expect(throws: AgentProfileIconCatalogue.DecodeError.tooManyEntries) {
            try AgentProfileIconCatalogue.decode(data, kind: .symbol)
        }
    }

    @Test("A missing bundle resource gives an empty catalogue, not a crash")
    func missingResource() {
        let empty = AgentProfileIconCatalogue.load(bundle: Bundle(for: BundleMarker.self))
        #expect(empty.symbols.isEmpty && empty.emoji.isEmpty)
    }

    // MARK: Tint

    @Test("The tint converts to the terminal colour type and back")
    func tintConversion() throws {
        let icon = try #require(
            AgentProfileIcon(kind: .symbol, value: "star.fill", tint: "success"))
        #expect(icon.sessionColor == .success)
        let custom = try #require(icon.withSessionColor(.custom(hex: "#A1B2C3")))
        #expect(custom.tint == "#A1B2C3")
        #expect(custom.sessionColor == .custom(hex: "#A1B2C3"))
        #expect(icon.withSessionColor(nil)?.tint == nil)
        let emoji = try #require(AgentProfileIcon(kind: .emoji, value: "😀"))
        #expect(emoji.withSessionColor(.accent) == nil)
    }

    // MARK: Recents

    private func makeDefaults() throws -> (UserDefaults, String) {
        let name = "AgentProfileIconRecentsTests-\(UUID().uuidString)"
        return (try #require(UserDefaults(suiteName: name)), name)
    }

    @Test("Recents keep 8, newest first, with no duplicate")
    func recentsOrder() throws {
        let (defaults, name) = try makeDefaults()
        defer { defaults.removePersistentDomain(forName: name) }
        let catalogue = AgentProfileIconCatalogue.bundled
        let recents = AgentProfileIconRecents(defaults: defaults)
        let icons = try catalogue.symbols.prefix(10).map {
            try #require(AgentProfileIcon(kind: .symbol, value: $0.value))
        }
        for icon in icons { recents.record(icon) }
        var loaded = recents.load(in: catalogue)
        #expect(loaded == Array(icons.suffix(8).reversed()))
        // Record the oldest kept one again: it moves to the front, once.
        let again = loaded[7]
        recents.record(again)
        loaded = recents.load(in: catalogue)
        #expect(loaded.count == 8)
        #expect(loaded.first == again)
        #expect(Set(loaded.map(\.value)).count == 8)
    }

    @Test("Recents drop a tint, and an icon outside the catalogue")
    func recentsDrop() throws {
        let (defaults, name) = try makeDefaults()
        defer { defaults.removePersistentDomain(forName: name) }
        let catalogue = AgentProfileIconCatalogue.bundled
        let recents = AgentProfileIconRecents(defaults: defaults)
        let entry = try #require(catalogue.symbols.first)
        recents.record(
            try #require(AgentProfileIcon(kind: .symbol, value: entry.value, tint: "error")))
        recents.record(try #require(AgentProfileIcon(kind: .symbol, value: "trash")))
        let loaded = recents.load(in: catalogue)
        #expect(loaded.map(\.value) == [entry.value])
        #expect(loaded.first?.tint == nil)
    }

    @Test("Recents keep 8 of each kind")
    func recentsPerKind() throws {
        let (defaults, name) = try makeDefaults()
        defer { defaults.removePersistentDomain(forName: name) }
        let catalogue = AgentProfileIconCatalogue.bundled
        let recents = AgentProfileIconRecents(defaults: defaults)
        for entry in catalogue.symbols.prefix(8) {
            recents.record(try #require(AgentProfileIcon(kind: .symbol, value: entry.value)))
        }
        for entry in catalogue.emoji.prefix(9) {
            recents.record(try #require(AgentProfileIcon(kind: .emoji, value: entry.value)))
        }
        let loaded = recents.load(in: catalogue)
        #expect(loaded.filter { $0.kind == .symbol }.count == 8)
        #expect(loaded.filter { $0.kind == .emoji }.count == 8)
    }

    @Test("Bad stored recents give an empty list")
    func recentsBadData() throws {
        let (defaults, name) = try makeDefaults()
        defer { defaults.removePersistentDomain(forName: name) }
        defaults.set(Data("not json".utf8), forKey: AgentProfileIconRecents.key)
        let recents = AgentProfileIconRecents(defaults: defaults)
        #expect(recents.load(in: .bundled).isEmpty)
    }

    private final class BundleMarker {}
}
