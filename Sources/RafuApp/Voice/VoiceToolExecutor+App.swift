import Foundation
import RafuCore

/// The runner for the small app voice tools (`VoiceAppTools.area`). Empty on
/// purpose: the area declares no tool, so `routeAppTool` never calls it. The
/// small app tools package fills this file.
extension VoiceToolExecutor {
    static func runAppTool(
        _ name: String, arguments: [String: Any], host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        failure("unknown_tool", unknownToolMessage)
    }
}
