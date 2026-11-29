import AppKit

/// The one way for a surface outside a workspace window (Settings, the menu
/// bar card) to show the Agents pane: the key workspace window, else the
/// first one, comes to the front and shows the pane. With no workspace
/// window, a new one opens and shows the pane.
@MainActor
enum AgentsPaneRouter {
    static func showAgentsPane(registry: WorkspaceWindowRegistry = .shared) {
        if let session = registry.frontmostSession() {
            session.showNavigator(.agents)
            registry.focus(session: session)
            return
        }
        NSApp.activate()
        registry.openWorkspaceWindow(showing: .agents)
    }
}
