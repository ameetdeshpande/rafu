import Foundation
import RafuCore
import Testing

@testable import RafuApp

/// The Antigravity tool entry (Agents pane ▸ Antigravity ▸ Setup). Every file is in a temporary
/// home folder; no test writes to the real `~/.gemini`.
@Suite("Antigravity tool entry setup")
@MainActor
struct AntigravityToolServerSetupTests {
    private final class Home: Sendable {
        let url = FileManager.default.temporaryDirectory.appending(
            path: "rafu-agy-setup-\(UUID().uuidString)", directoryHint: .isDirectory)
        init() {
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        }
        deinit { try? FileManager.default.removeItem(at: url) }
    }

    private let cli = URL(fileURLWithPath: "/Applications/Rafu.app/Contents/SharedSupport/bin/rafu")

    @Test("A recorded Connect and Disconnect set the row state and the message")
    func recordedChanges() async throws {
        let home = Home()
        let model = AntigravityToolServerSetupModel(
            home: home.url, cliURL: cli, identity: .lightning)
        #expect(model.entryName == "rafu-lightning")
        #expect(model.destination.path.hasSuffix(".gemini/config/mcp_config.json"))
        await model.refresh()
        #expect(model.status == .notConnected)
        let connect = try AntigravityToolServerConfiguration.plan(
            destination: model.destination, existing: nil, cliPath: cli.path,
            entryName: model.entryName, removing: false)
        model.record(connect)
        #expect(model.status == .connected)
        #expect(model.message?.contains("Connected") == true)
        let disconnect = try AntigravityToolServerConfiguration.plan(
            destination: model.destination, existing: connect.after, cliPath: cli.path,
            entryName: model.entryName, removing: true)
        model.record(disconnect)
        #expect(model.status == .notConnected)
    }

    @Test("Refresh reads connected and needs-update states from the file")
    func refreshReadsTheFile() async throws {
        let home = Home()
        let model = AntigravityToolServerSetupModel(home: home.url, cliURL: cli, identity: .release)
        let folder = model.destination.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let change = try AntigravityToolServerConfiguration.plan(
            destination: model.destination, existing: nil, cliPath: cli.path, entryName: "rafu",
            removing: false)
        try change.after.write(to: model.destination)
        await model.refresh()
        #expect(model.status == .connected)

        let moved = AntigravityToolServerSetupModel(
            home: home.url, cliURL: URL(fileURLWithPath: "/elsewhere/rafu"), identity: .release)
        await moved.refresh()
        #expect(moved.status == .stale)
    }

    @Test("A failure gives plain words and no file content")
    func failureWords() {
        for error in [
            AgentHookConfigurationError.symlinkedConfiguration, .unparseableConfiguration,
            .unexpectedStructure, .configurationTooLarge, .changedSinceReview, .fileSystemFailure,
            .helperMissing,
        ] {
            let text = AntigravityToolServerSetupModel.explanation(error)
            #expect(!text.isEmpty)
            #expect(!text.contains("{"))
            #expect(!text.contains("mcpServers"))
        }
    }

    @Test("The status words name every state with a glyph")
    func words() {
        let states: [AntigravityToolServerSetupModel.Status] = [
            .unknown, .notConnected, .connected, .stale,
        ]
        #expect(
            states.map(AgentSetupPresentation.toolsWord)
                == ["Checking", "Not connected", "Connected", "Needs update"])
        #expect(Set(states.map(AgentSetupPresentation.toolsSymbol)).count == 4)
        #expect(EnsembleAntigravityToolsCopy.footer.contains("~/.gemini/config/mcp_config.json"))
        #expect(EnsembleAntigravityToolsCopy.footer.contains("No token is written"))
        #expect(!EnsembleAntigravityToolsCopy.footer.contains("Canvas"))
        #expect(!EnsembleAntigravityToolsCopy.footer.contains("Conductor"))
    }
}
