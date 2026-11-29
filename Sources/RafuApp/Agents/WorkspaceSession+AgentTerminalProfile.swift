import Foundation
import RafuCore

/// Starts an Agent Terminal from the Agents pane or the command palette,
/// with the default account or with one agent profile.
extension WorkspaceSession {
    static let agentTerminalErrorTitle = "Agent Terminal"

    /// A new Agent Terminal at the workspace root with the agent's current
    /// default model. With `profile`, the agent uses that account folder; a
    /// profile whose folder is missing does not start and shows why. It
    /// never starts the agent with the default account in its place.
    func startAgentTerminal(_ option: AgentTerminalOption, profile: AgentProfile? = nil) {
        guard let root = rootURL, option.isReady else { return }
        let model = ConductorSettingsModel.shared.defaultModel(for: option.id)
        do {
            let specification = try AgentTerminalLaunchService(workspaceRoot: root).specification(
                option: option, model: model.isEmpty ? nil : model, startingDirectory: root,
                profile: profile)
            openAgentTerminal(spec: specification)
        } catch AgentTerminalLaunchError.profileFolderMissing {
            presentAgentTerminalMessage(
                Self.profileFolderMissingMessage(
                    agent: option.displayName, profile: profile?.name ?? ""))
        } catch {
            // `unavailable` and the other cases: the row's state already says
            // why, as before this change.
        }
    }

    nonisolated static func profileFolderMissingMessage(agent: String, profile: String) -> String {
        "The folder of the profile \(profile) is missing. Rafu did not start \(agent). Select Check on the profile in the Agents pane, or remove the profile."
    }

    private func presentAgentTerminalMessage(_ message: String) {
        openFolderErrorTitle = Self.agentTerminalErrorTitle
        openFolderErrorMessage = message
        isOpenFolderErrorPresented = true
    }
}
