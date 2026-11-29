import Foundation
import RafuCore

/// The runner for the Up next answer voice tools (`VoiceRequestTools.area`).
/// Empty on purpose: the area declares no tool, so `routeAppTool` never calls
/// it. The Up next voice package fills this file.
extension VoiceToolExecutor {
    static func runRequestTool(
        _ name: String, arguments: [String: Any], host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        failure("unknown_tool", unknownToolMessage)
    }
}
