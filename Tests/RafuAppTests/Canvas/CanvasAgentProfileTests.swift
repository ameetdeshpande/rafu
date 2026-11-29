import Foundation
import RafuCore
import Testing

@testable import RafuApp

/// The profile list and folders a test controls.
@MainActor
final class CanvasAgentProfileWorld {
    @MainActor final class ProfileBox {
        var value: [AgentProfile] = []
    }

    @MainActor final class StatusBox {
        var value: AgentProfileStatus?
    }

    actor FolderBox {
        private var folders: Set<String> = []
        func set(_ value: Set<String>) { folders = value }
        func contains(_ path: String) -> Bool { folders.contains(path) }
    }

    var folders: Set<String>
    let suiteName = TestDefaultsSuite.name("CanvasAgentProfileTests")
    let model: CanvasAgentProfiles
    private let profileBox = ProfileBox()
    private let folderBox = FolderBox()
    let statusBox = StatusBox()

    init(profiles: [AgentProfile] = []) {
        folders = Set(profiles.map(\.configDirectory))
        profileBox.value = profiles
        let box = profileBox
        let folderBox = folderBox
        let statusBox = statusBox
        model = CanvasAgentProfiles(
            assignments: AgentProfileAssignmentStore(
                defaults: UserDefaults(suiteName: suiteName)!),
            loadProfiles: { box.value }, folderExists: { await folderBox.contains($0) },
            status: { _ in statusBox.value })
    }

    var profiles: [AgentProfile] { profileBox.value }

    /// Makes the folder set visible to the async check before a test asks.
    func syncFolders() async {
        await folderBox.set(folders)
    }

    func set(profiles next: [AgentProfile]) {
        profileBox.value = next
    }

    deinit { TestDefaultsSuite.remove(suiteName) }
}

/// Removes the fixture's temporary workspace when the fixture goes away.
private final class ProfileScratchFolder: Sendable {
    let url = FileManager.default.temporaryDirectory.appending(
        path: "rafu-agent-profiles-\(UUID().uuidString)")
    init() { try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true) }
    deinit { try? FileManager.default.removeItem(at: url) }
}

/// One board with one terminal node ("Lead") whose bridge token is known.
@MainActor
struct CanvasAgentProfileBoard {
    let session: WorkspaceSession
    let board: CanvasBoardState
    let lead: CanvasCard
    let bridge: CanvasLiveBridge
    let token = "profile-tests-private-capability"
    let client = UUID().uuidString
    private let scratch = ProfileScratchFolder()

    init() async throws {
        let scratch = scratch
        let session = WorkspaceSession(
            restorationStore: WorkspaceRestorationStore(
                defaultsSuiteName: TestDefaultsSuite.name("dev.rafu.canvas-profile-tests"),
                bookmarkMaker: { _ in throw CancellationError() }),
            closeSaveTracker: WorkspaceCloseSaveTracker(),
            canvasStore: WorkspaceCanvasStore(
                persistence: CanvasPersistenceStore(directory: scratch.url.appending(path: "state"))
            ))
        #expect(await session.canvas.configure(root: scratch.url))
        session.descriptor = WorkspaceDescriptor(
            displayName: "Profile test",
            location: .local(LocalWorkspaceReference(path: scratch.url.path)))
        session.spawnsHeadlessCanvasTerminals = false
        let board = try #require(await session.canvas.create(title: "Profile test"))
        let shell = TerminalShell(path: "/bin/zsh", name: "zsh", isDefault: true)
        let profile = TerminalPaneLaunchProfile(shell: .preferredShell, startingFolder: .root)
        let group = try session.terminal.createLiveGroup(
            instantiation: .ordinaryShell(startingDirectory: "/tmp", shell: shell, profile: profile)
        )
        let id = try #require(group.panes.first?.sessionID)
        let controller = try #require(session.terminal.sessions.first { $0.id == id })
        try board.add(title: "Lead", content: .terminal(groupID: group.id))
        let lead = try #require(board.cards.first)
        let bridge = CanvasLiveBridge(location: { controllerID in
            guard controllerID == id, let card = board.cards.first else { return nil }
            return (session, board, card)
        })
        bridge.install(controller: controller, token: token)
        session.installCanvasResources(for: board)
        session.canvasResources[board.id]?.present(owner: UUID())
        self.session = session
        self.board = board
        self.lead = lead
        self.bridge = bridge
    }

    var place: CanvasAgentProfilePlace {
        CanvasAgentProfilePlace(board: board, card: lead.id, session: session)
    }

    /// Connects an agent of `provider` in the Lead node.
    func register(_ provider: String) async {
        #expect(
            await bridge.handle(
                CanvasBridgeRequest(
                    token: token, operation: "register", clientID: client, provider: provider)
            ).error == nil)
    }

    /// The launcher's question. `attached` is what the launcher sends for an
    /// interactive start that attaches the bridge.
    func ask(_ provider: String, token: String? = nil, attached: Bool = true) async
        -> CanvasBridgeResponse
    {
        await bridge.handle(
            CanvasBridgeRequest(
                token: token ?? self.token, operation: CanvasBridgeAgentProfile.profileOperation,
                provider: provider, attached: attached ? true : nil))
    }
}

@Suite("Agent profiles on the Ensemble")
@MainActor
struct CanvasAgentProfileTests {
    static let personal = AgentProfile(
        kind: .claude, name: "Personal", configDirectory: "/Users/u/.claude-personal")
    static let work = AgentProfile(
        kind: .codex, name: "Work", configDirectory: "/Users/u/.codex-work",
        cleansProviderVariables: false)

    @Test("A node with no profile answers none")
    func noneForDefault() async throws {
        let world = CanvasAgentProfileWorld(profiles: [Self.personal])
        let fixture = try await CanvasAgentProfileBoard()
        await world.syncFolders()
        let response = await CanvasAgentProfiles.$override.withValue(world.model) {
            await fixture.ask("claude")
        }
        #expect(response.error == nil)
        #expect(response.agentProfile == CanvasBridgeAgentProfile.defaultAccount)
    }

    @Test("A node with a profile answers the folder, the name and the remove list")
    func profileAnswer() async throws {
        let world = CanvasAgentProfileWorld(profiles: [Self.personal, Self.work])
        let fixture = try await CanvasAgentProfileBoard()
        await world.syncFolders()
        world.model.assignments.setNodeChoice(
            .profile(Self.personal.id), board: fixture.board.id, card: fixture.lead.id,
            kind: .claude)
        world.model.assignments.setBoardChoice(
            .profile(Self.work.id), board: fixture.board.id, kind: .codex)
        let (claude, codex) = await CanvasAgentProfiles.$override.withValue(world.model) {
            (await fixture.ask("claude"), await fixture.ask("codex"))
        }
        #expect(
            claude.agentProfile
                == CanvasBridgeAgentProfile(
                    state: .profile, name: "Personal", configDirectory: "/Users/u/.claude-personal",
                    removes: AgentProfileKind.claude.removedVariables))
        // The switch is off for Work: nothing is removed.
        #expect(
            codex.agentProfile
                == CanvasBridgeAgentProfile(
                    state: .profile, name: "Work", configDirectory: "/Users/u/.codex-work",
                    removes: []))
        #expect(
            world.model.profileInUse(at: fixture.place, kind: .claude) == .some(Self.personal.id))
    }

    @Test("Only an attached interactive start records the profile in use")
    func onlyAttachedStartRecordsUse() async throws {
        let world = CanvasAgentProfileWorld(profiles: [Self.personal])
        let fixture = try await CanvasAgentProfileBoard()
        await world.syncFolders()
        world.model.assignments.setNodeChoice(
            .profile(Self.personal.id), board: fixture.board.id, card: fixture.lead.id,
            kind: .claude)
        await CanvasAgentProfiles.$override.withValue(world.model) {
            // `claude --version` in a subshell: the answer is the same, the
            // record is not written.
            let version = await fixture.ask("claude", attached: false)
            #expect(version.agentProfile?.state == .profile)
            #expect(world.model.profileInUse(at: fixture.place, kind: .claude) == nil)
            // An attached start records it.
            _ = await fixture.ask("claude")
            #expect(
                world.model.profileInUse(at: fixture.place, kind: .claude)
                    == .some(Self.personal.id))
            // The selection changes while that agent runs. A question from a
            // subshell must not overwrite the record of the running agent.
            world.model.assignments.setNodeChoice(
                .default, board: fixture.board.id, card: fixture.lead.id, kind: .claude)
            let subshell = await fixture.ask("claude", attached: false)
            #expect(subshell.agentProfile == .defaultAccount)
            #expect(
                world.model.profileInUse(at: fixture.place, kind: .claude)
                    == .some(Self.personal.id))
        }
    }

    @Test("A removed profile or a missing folder answers missing")
    func missing() async throws {
        let world = CanvasAgentProfileWorld(profiles: [Self.personal])
        let fixture = try await CanvasAgentProfileBoard()
        world.model.assignments.setNodeChoice(
            .profile(Self.personal.id), board: fixture.board.id, card: fixture.lead.id,
            kind: .claude)
        world.folders = []
        await world.syncFolders()
        let noFolder = await CanvasAgentProfiles.$override.withValue(world.model) {
            await fixture.ask("claude")
        }
        #expect(noFolder.agentProfile == .missing)
        world.folders = [Self.personal.configDirectory]
        await world.syncFolders()
        world.set(profiles: [])
        let removed = await CanvasAgentProfiles.$override.withValue(world.model) {
            await fixture.ask("claude")
        }
        #expect(removed.agentProfile == .missing)
    }

    @Test("An unknown token, or provider gemini, is refused")
    func refusals() async throws {
        let world = CanvasAgentProfileWorld()
        let fixture = try await CanvasAgentProfileBoard()
        let (unknown, gemini) = await CanvasAgentProfiles.$override.withValue(world.model) {
            (await fixture.ask("claude", token: "other"), await fixture.ask("gemini"))
        }
        #expect(unknown.error != nil)
        #expect(unknown.agentProfile == nil)
        #expect(gemini.error != nil)
        #expect(gemini.agentProfile == nil)
    }

    @Test("A board file holds no profile name and no profile id")
    func boardFileHasNoProfile() async throws {
        let world = CanvasAgentProfileWorld(profiles: [Self.personal])
        let fixture = try await CanvasAgentProfileBoard()
        world.model.assignments.setNodeChoice(
            .profile(Self.personal.id), board: fixture.board.id, card: fixture.lead.id,
            kind: .claude)
        world.model.assignments.setBoardChoice(
            .profile(Self.personal.id), board: fixture.board.id, kind: .claude)
        let bytes = try JSONEncoder().encode(fixture.board.snapshot())
        let text = String(decoding: bytes, as: UTF8.self)
        #expect(!text.contains("Personal"))
        #expect(!text.contains(Self.personal.id.uuidString))
        #expect(!text.contains("claude-personal"))
    }

    @Test("With no agent running, a selection changes at once and the badge follows")
    func selectWithoutAgent() async throws {
        let world = CanvasAgentProfileWorld(profiles: [Self.personal])
        let fixture = try await CanvasAgentProfileBoard()
        CanvasAgentProfiles.$override.withValue(world.model) {
            CanvasAgentProfileSwitch.request(
                .profile(Self.personal.id), kind: .claude, card: fixture.lead,
                board: fixture.board, session: fixture.session, bridge: fixture.bridge)
        }
        #expect(world.model.pendingSwitch == nil)
        #expect(
            world.model.resolution(at: fixture.place, kind: .claude)
                == .profile(Self.personal.id, .node))
        let badge = world.model.badge(at: fixture.place, runningKind: nil, home: "/Users/u")
        #expect(badge?.text == "Personal")
    }

    @Test("While an agent runs, a selection asks first; At Next Start applies it")
    func selectWhileAgentRuns() async throws {
        let world = CanvasAgentProfileWorld(profiles: [Self.personal])
        let fixture = try await CanvasAgentProfileBoard()
        await fixture.register("claude")
        CanvasAgentProfiles.$override.withValue(world.model) {
            CanvasAgentProfileSwitch.request(
                .profile(Self.personal.id), kind: .claude, card: fixture.lead,
                board: fixture.board, session: fixture.session, bridge: fixture.bridge)
        }
        let pending = try #require(world.model.pendingSwitch)
        #expect(pending.title == "Use the profile Personal in this node?")
        #expect(
            pending.message
                == "Claude Code runs in this node with the default account. A conversation cannot move to another account."
        )
        #expect(world.model.resolution(at: fixture.place, kind: .claude) == .default)
        CanvasAgentProfiles.$override.withValue(world.model) {
            CanvasAgentProfileSwitch.confirm(pending, session: fixture.session)
        }
        #expect(world.model.pendingSwitch == nil)
        #expect(
            world.model.resolution(at: fixture.place, kind: .claude)
                == .profile(Self.personal.id, .node))
    }

    @Test("Board and workspace defaults apply to a node with no choice of its own")
    func defaults() async throws {
        let world = CanvasAgentProfileWorld(profiles: [Self.personal, Self.work])
        let fixture = try await CanvasAgentProfileBoard()
        world.model.selectWorkspaceDefault(
            .profile(Self.work.id), kind: .codex, session: fixture.session)
        #expect(
            world.model.resolution(at: fixture.place, kind: .codex)
                == .profile(Self.work.id, .workspace))
        world.model.selectBoardDefault(
            .default, kind: .codex, board: fixture.board, session: fixture.session)
        #expect(world.model.resolution(at: fixture.place, kind: .codex) == .default)
        world.model.selectBoardDefault(
            nil, kind: .codex, board: fixture.board, session: fixture.session)
        let badge = try #require(
            world.model.badge(at: fixture.place, runningKind: .codex, home: "/Users/u"))
        #expect(badge.help.hasSuffix("From this workspace's default."))
    }
}
