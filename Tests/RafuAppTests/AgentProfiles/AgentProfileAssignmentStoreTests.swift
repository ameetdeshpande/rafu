import Foundation
import RafuCore
import Testing

@testable import RafuApp

@Suite("Agent profile assignments on this Mac")
@MainActor
struct AgentProfileAssignmentStoreTests {
    private let board = CanvasID()
    private let card = CanvasCardID()
    private let workspace = TerminalGroupWorkspaceKey(
        standardizedRoot: URL(fileURLWithPath: "/tmp/rafu-assignment-tests"))

    private func withStore(_ body: (AgentProfileAssignmentStore, UserDefaults) throws -> Void)
        rethrows
    {
        let name = TestDefaultsSuite.name("AgentProfileAssignmentStoreTests")
        defer { TestDefaultsSuite.remove(name) }
        let defaults = UserDefaults(suiteName: name)!
        try body(AgentProfileAssignmentStore(defaults: defaults), defaults)
    }

    @Test("The node's choice wins over the board's, and the board's over the workspace's")
    func levels() {
        withStore { store, _ in
            let a = UUID()
            let b = UUID()
            let c = UUID()
            #expect(
                store.resolve(node: card, board: board, workspace: workspace, kind: .claude)
                    == .default)
            store.setWorkspaceChoice(.profile(a), workspace: workspace, kind: .claude)
            #expect(
                store.resolve(node: card, board: board, workspace: workspace, kind: .claude)
                    == .profile(a, .workspace))
            store.setBoardChoice(.profile(b), board: board, kind: .claude)
            #expect(
                store.resolve(node: card, board: board, workspace: workspace, kind: .claude)
                    == .profile(b, .board))
            store.setNodeChoice(.profile(c), board: board, card: card, kind: .claude)
            #expect(
                store.resolve(node: card, board: board, workspace: workspace, kind: .claude)
                    == .profile(c, .node))
            // An explicit Default on the node beats a board default.
            store.setNodeChoice(.default, board: board, card: card, kind: .claude)
            #expect(
                store.resolve(node: card, board: board, workspace: workspace, kind: .claude)
                    == .default)
            // Removing the node's choice follows the board again.
            store.setNodeChoice(nil, board: board, card: card, kind: .claude)
            #expect(
                store.resolve(node: card, board: board, workspace: workspace, kind: .claude)
                    == .profile(b, .board))
            // Kinds are independent.
            #expect(
                store.resolve(node: card, board: board, workspace: workspace, kind: .codex)
                    == .default)
        }
    }

    @Test("Node entries are bounded (4,096 in the app); the oldest change goes first")
    func bound() {
        #expect(AgentProfileAssignmentStore.nodeLimit == 4_096)
        withStore { _, defaults in
            let store = AgentProfileAssignmentStore(defaults: defaults, nodeLimit: 8)
            let first = CanvasCardID()
            let second = CanvasCardID()
            let profile = UUID()
            store.setNodeChoice(.profile(profile), board: board, card: first, kind: .claude)
            store.setNodeChoice(.profile(profile), board: board, card: second, kind: .claude)
            // A new change moves an entry to the newest place.
            store.setNodeChoice(.default, board: board, card: first, kind: .claude)
            for _ in 0..<7 {
                store.setNodeChoice(
                    .profile(profile), board: board, card: CanvasCardID(), kind: .claude)
            }
            #expect(store.nodeEntryCount == 8)
            #expect(store.nodeChoice(board: board, card: second, kind: .claude) == nil)
            #expect(store.nodeChoice(board: board, card: first, kind: .claude) == .default)
        }
    }

    @Test("Prune keeps only listed cards; removing a board drops its entries and default")
    func pruneAndRemove() {
        withStore { store, _ in
            let kept = CanvasCardID()
            let gone = CanvasCardID()
            let other = CanvasID()
            let profile = UUID()
            for id in [kept, gone] {
                store.setNodeChoice(.profile(profile), board: board, card: id, kind: .codex)
            }
            store.setNodeChoice(.profile(profile), board: other, card: gone, kind: .codex)
            store.prune(board: board, keeping: [kept])
            #expect(store.nodeChoice(board: board, card: kept, kind: .codex) != nil)
            #expect(store.nodeChoice(board: board, card: gone, kind: .codex) == nil)
            #expect(store.nodeChoice(board: other, card: gone, kind: .codex) != nil)
            store.setBoardChoice(.profile(profile), board: board, kind: .codex)
            store.removeBoard(board)
            #expect(store.nodeChoice(board: board, card: kept, kind: .codex) == nil)
            #expect(store.boardChoice(board: board, kind: .codex) == nil)
            #expect(store.nodeCount(using: profile) == 1)
        }
    }

    @Test("A round trip through user defaults keeps every level")
    func roundTrip() {
        withStore { store, defaults in
            let profile = UUID()
            store.setNodeChoice(.profile(profile), board: board, card: card, kind: .claude)
            store.setBoardChoice(.default, board: board, kind: .codex)
            store.setWorkspaceChoice(.profile(profile), workspace: workspace, kind: .codex)
            let reloaded = AgentProfileAssignmentStore(defaults: defaults)
            #expect(
                reloaded.nodeChoice(board: board, card: card, kind: .claude) == .profile(profile))
            #expect(reloaded.boardChoice(board: board, kind: .codex) == .default)
            #expect(
                reloaded.workspaceChoice(workspace: workspace, kind: .codex) == .profile(profile))
            // The stored bytes hold ids only: no name and no folder.
            let text = String(
                decoding: defaults.data(forKey: AgentProfileAssignmentStore.key) ?? Data(),
                as: UTF8.self)
            #expect(!text.contains("/"))
        }
    }

    @Test("Bytes that do not decode give an empty store and no crash")
    func unreadable() {
        withStore { _, defaults in
            defaults.set(Data("not json".utf8), forKey: AgentProfileAssignmentStore.key)
            let store = AgentProfileAssignmentStore(defaults: defaults)
            #expect(store.nodeEntryCount == 0)
        }
    }
}
