import Foundation
import RafuCore
import Testing

@testable import RafuApp

@MainActor
@Suite("Agent profile icon picker model")
struct AgentProfileIconPickerModelTests {
    private typealias Entry = AgentProfileIconCatalogue.Entry

    private func entry(_ id: String, _ category: String, keywords: [String] = []) -> Entry {
        Entry(id: id, name: id.capitalized, category: category, value: id, keywords: keywords)
    }

    private func makeCatalogue() -> AgentProfileIconCatalogue {
        AgentProfileIconCatalogue(
            symbols: [
                entry("alpha", "One", keywords: ["first"]), entry("beta", "One"),
                entry("gamma", "Two", keywords: ["third"]), entry("delta", "Two"),
                entry("epsilon", "Two"),
            ],
            emoji: [
                Entry(
                    id: "grin", name: "Grin", category: "Faces", value: "😀", keywords: ["happy"]),
                Entry(
                    id: "rocket", name: "Rocket", category: "Travel", value: "🚀",
                    keywords: ["launch"]),
            ])
    }

    private func makeDefaults() throws -> (AgentProfileIconRecents, () -> Void) {
        let name = "AgentProfileIconPickerModelTests-\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        return (
            AgentProfileIconRecents(defaults: defaults),
            { defaults.removePersistentDomain(forName: name) }
        )
    }

    private func makeModel(
        _ recents: AgentProfileIconRecents,
        selection: AgentProfileIcon = .fallback,
        showsColourRow: Bool = false,
        showsEmojiTab: Bool = true,
        catalogue: AgentProfileIconCatalogue? = nil
    ) -> AgentProfileIconPickerModel {
        AgentProfileIconPickerModel(
            catalogue: catalogue ?? makeCatalogue(), recents: recents, selection: selection,
            showsColourRow: showsColourRow, showsEmojiTab: showsEmojiTab)
    }

    // MARK: Sections

    @Test("With no recents and no query there is one section for each category")
    func sectionsWithoutRecents() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let model = makeModel(recents)
        #expect(model.sections.map(\.title) == ["One", "Two"])
        #expect(model.tileCount == 5)
        #expect(model.flatTiles.map(\.index) == [0, 1, 2, 3, 4])
    }

    @Test("Recents make a Recent section first, and its tile ids differ from the category's")
    func sectionsWithRecents() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        recents.record(try #require(AgentProfileIcon(kind: .symbol, value: "gamma")))
        let model = makeModel(recents)
        #expect(model.sections.map(\.title) == ["Recent", "One", "Two"])
        #expect(model.sections[0].tiles.map(\.entry.id) == ["gamma"])
        let ids = model.flatTiles.map(\.id)
        #expect(Set(ids).count == ids.count)
    }

    @Test("Recents of the other kind stay out of this tab")
    func recentsPerTab() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        recents.record(try #require(AgentProfileIcon(kind: .emoji, value: "🚀")))
        let model = makeModel(recents)
        #expect(model.sections.map(\.title) == ["One", "Two"])
        model.setTab(.emoji)
        #expect(model.sections.map(\.title) == ["Recent", "Faces", "Travel"])
    }

    @Test("A query gives one Results section")
    func querySection() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        recents.record(try #require(AgentProfileIcon(kind: .symbol, value: "gamma")))
        let model = makeModel(recents)
        model.setQuery("third")
        #expect(model.sections.map(\.title) == ["Results"])
        #expect(model.flatTiles.map(\.entry.id) == ["gamma"])
        model.setQuery("zzzqxj")
        #expect(model.sections.isEmpty)
        model.setQuery("  ")
        #expect(model.sections.first?.title == "Recent")
    }

    @Test("A tab change keeps the query and resets the highlight")
    func tabChange() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let model = makeModel(recents)
        model.move(.right)
        model.move(.right)
        #expect(model.highlighted == 2)
        model.setQuery("ha")
        #expect(model.flatTiles.map(\.entry.id) == ["alpha"])
        model.setTab(.emoji)
        #expect(model.query == "ha")
        #expect(model.highlighted == 0)
        #expect(model.tab == .emoji)
        #expect(model.flatTiles.map(\.entry.id) == ["grin"])
    }

    @Test("A new query resets the highlight")
    func queryResetsHighlight() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let model = makeModel(recents)
        model.move(.right)
        #expect(model.highlighted == 1)
        model.setQuery("ha")
        #expect(model.highlighted == 0)
    }

    @Test("The start selection sets the tab and the highlight")
    func startSelection() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let symbol = try #require(AgentProfileIcon(kind: .symbol, value: "delta"))
        #expect(makeModel(recents, selection: symbol).highlighted == 3)
        let emoji = try #require(AgentProfileIcon(kind: .emoji, value: "🚀"))
        let model = makeModel(recents, selection: emoji)
        #expect(model.tab == .emoji)
        #expect(model.highlighted == 1)
        #expect(model.isSelected(model.flatTiles[1]))
        #expect(!model.isSelected(model.flatTiles[0]))
    }

    // MARK: Tabs

    @Test("showsEmojiTab false gives one tab")
    func noEmojiTab() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let model = makeModel(recents, showsEmojiTab: false)
        #expect(model.tabs == [.symbols])
        model.setTab(.emoji)
        #expect(model.tab == .symbols)
        let emoji = try #require(AgentProfileIcon(kind: .emoji, value: "😀"))
        #expect(makeModel(recents, selection: emoji, showsEmojiTab: false).tab == .symbols)
    }

    @Test("An empty emoji list gives one tab")
    func emptyEmoji() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let catalogue = AgentProfileIconCatalogue(symbols: makeCatalogue().symbols, emoji: [])
        #expect(makeModel(recents, catalogue: catalogue).tabs == [.symbols])
    }

    // MARK: Selection

    @Test("select writes the selection and the recents")
    func selectWrites() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let catalogue = makeCatalogue()
        let model = makeModel(recents, catalogue: catalogue)
        model.move(.down)
        model.selectHighlighted()
        let chosen = model.selection
        #expect(chosen.kind == .symbol)
        #expect(chosen.value == "alpha" || chosen.value == "beta" || chosen.value == "gamma")
        #expect(chosen.value == model.highlightedTile?.entry.value)
        #expect(recents.load(in: catalogue).map(\.value) == [chosen.value])
    }

    @Test("The tint goes on a symbol only when the colour row is on")
    func tintOnSymbol() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let off = makeModel(recents, showsColourRow: false)
        off.setTint(.success)
        off.select(off.flatTiles[0].entry)
        #expect(off.selection.tint == nil)

        let on = makeModel(recents, showsColourRow: true)
        on.setTint(.success)
        on.select(on.flatTiles[0].entry)
        #expect(on.selection.tint == "success")
        // A colour change after the choice recolours the selection.
        on.setTint(.custom(hex: "#112233"))
        #expect(on.selection.tint == "#112233")
        on.setTint(nil)
        #expect(on.selection.tint == nil)
    }

    @Test("The tint never goes on an emoji")
    func tintNeverOnEmoji() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let model = makeModel(recents, showsColourRow: true)
        model.setTint(.error)
        model.setTab(.emoji)
        #expect(!model.showsColour)
        model.select(model.flatTiles[0].entry)
        #expect(model.selection.kind == .emoji)
        #expect(model.selection.tint == nil)
        model.setTint(.accent)
        #expect(model.selection.tint == nil)
    }

    @Test("The colour row shows only for symbols and only when asked")
    func colourRowVisibility() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        #expect(!makeModel(recents, showsColourRow: false).showsColour)
        let model = makeModel(recents, showsColourRow: true)
        #expect(model.showsColour)
        model.setTab(.emoji)
        #expect(!model.showsColour)
    }

    @Test("The start selection keeps its tint")
    func startTint() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let icon = try #require(AgentProfileIcon(kind: .symbol, value: "beta", tint: "warning"))
        let model = makeModel(recents, selection: icon, showsColourRow: true)
        #expect(model.tint == .warning)
    }

    @Test("remove gives the fallback and clears the colour")
    func remove() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let model = makeModel(recents, showsColourRow: true)
        model.setTint(.info)
        model.select(model.flatTiles[0].entry)
        model.remove()
        #expect(model.selection == .fallback)
        #expect(model.tint == nil)
    }

    @Test("random picks an entry of the current tab")
    func random() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let catalogue = makeCatalogue()
        let model = makeModel(recents, catalogue: catalogue)
        model.random()
        #expect(model.selection.kind == .symbol)
        #expect(catalogue.contains(model.selection))
        model.setTab(.emoji)
        model.random()
        #expect(model.selection.kind == .emoji)
        #expect(catalogue.contains(model.selection))
    }

    @Test("A model over an empty catalogue stays quiet")
    func emptyCatalogue() throws {
        let (recents, cleanup) = try makeDefaults()
        defer { cleanup() }
        let model = makeModel(recents, catalogue: .empty)
        #expect(model.sections.isEmpty)
        model.move(.down)
        model.selectHighlighted()
        model.random()
        #expect(model.selection == .fallback)
        #expect(model.highlighted == 0)
    }
}

@Suite("Agent profile icon grid navigation")
struct AgentProfileIconGridNavigationTests {
    private func move(
        _ index: Int, _ direction: AgentProfileIconGridNavigation.Direction, _ counts: [Int],
        columns: Int = 4
    ) -> Int {
        AgentProfileIconGridNavigation.move(
            index, direction, sectionCounts: counts, columns: columns)
    }

    @Test("Left and right stop at both ends")
    func leftRight() {
        #expect(move(0, .left, [5, 3]) == 0)
        #expect(move(7, .right, [5, 3]) == 7)
        #expect(move(2, .left, [5, 3]) == 1)
        #expect(move(2, .right, [5, 3]) == 3)
        // Right crosses a section edge by one tile in the flat list.
        #expect(move(4, .right, [5, 3]) == 5)
        #expect(move(5, .left, [5, 3]) == 4)
    }

    @Test("Up and down step by a row inside a section")
    func insideSection() {
        // Section of 12: three full rows of four.
        #expect(move(1, .down, [12]) == 5)
        #expect(move(5, .down, [12]) == 9)
        #expect(move(9, .up, [12]) == 5)
        #expect(move(5, .up, [12]) == 1)
    }

    @Test("Down from a full row into a short last row lands on its last tile")
    func downIntoShortRow() {
        // Section of 6: rows [0-3] and [4-5].
        #expect(move(1, .down, [6]) == 5)
        #expect(move(0, .down, [6]) == 4)
        #expect(move(3, .down, [6]) == 5)
    }

    @Test("Down across a section edge keeps the column, and clamps to a shorter first row")
    func downAcrossEdge() {
        // First section: rows [0-3], [4-5]. Second: [6-7], then [8-11].
        #expect(move(5, .down, [6, 2]) == 7)
        #expect(move(4, .down, [6, 2]) == 6)
        #expect(move(5, .down, [6, 6]) == 7)
        // Last row of the last section: no change.
        #expect(move(7, .down, [6, 2]) == 7)
    }

    @Test("Up across a section edge keeps the column, and clamps to a shorter last row")
    func upAcrossEdge() {
        // Second section starts at 6 with a full first row [6-9].
        #expect(move(8, .up, [6, 6]) == 5)
        #expect(move(6, .up, [6, 6]) == 4)
        #expect(move(9, .up, [6, 6]) == 5)
        // Full previous section: column 3 of its last row.
        #expect(move(11, .up, [8, 4]) == 7)
        // First row of the first section: no change.
        #expect(move(2, .up, [6, 6]) == 2)
    }

    @Test("A section edge skips an empty section")
    func emptySection() {
        #expect(move(3, .down, [4, 0, 4]) == 7)
        #expect(move(4, .up, [4, 0, 4]) == 0)
    }

    @Test("A single tile and an empty list")
    func degenerate() {
        for direction in [AgentProfileIconGridNavigation.Direction.left, .right, .up, .down] {
            #expect(move(0, direction, [1]) == 0)
            #expect(move(0, direction, []) == 0)
            #expect(move(5, direction, []) == 0)
            #expect(move(3, direction, [0, 0]) == 0)
        }
    }

    @Test("An index out of range is clamped")
    func clamped() {
        #expect(move(99, .left, [5]) == 3)
        #expect(move(-4, .right, [5]) == 1)
    }

    @Test("Eight columns, as the picker uses")
    func eightColumns() {
        let counts = [10, 20, 3]
        #expect(AgentProfileIconPickerMetrics.columns == 8)
        let columns = AgentProfileIconPickerMetrics.columns
        // Second tile of the first row goes down to the second row.
        #expect(move(1, .down, counts, columns: columns) == 9)
        // Down from the second row (offset 9) to the next section's first row.
        #expect(move(9, .down, counts, columns: columns) == 10 + 1)
        // Offset 17 of section 2 is column 1 of its last row; down keeps the
        // column in section 3 (3 tiles).
        #expect(move(10 + 17, .down, counts, columns: columns) == 30 + 1)
        // Column 3 does not exist in section 3: clamp to its last tile.
        #expect(move(10 + 19, .down, counts, columns: columns) == 30 + 2)
        // Up from the third section's first tile (column 0) to column 0 of
        // section 2's last row (offset 16).
        #expect(move(30, .up, counts, columns: columns) == 10 + 16)
    }

    @Test("The panel metrics follow from the tile size")
    func metrics() {
        #expect(AgentProfileIconPickerMetrics.gridWidth == 308)
        #expect(AgentProfileIconPickerMetrics.panelWidth > AgentProfileIconPickerMetrics.gridWidth)
    }
}
