import Foundation
import RafuCore

/// The runner for the Meetings voice tools (`VoiceMeetingTools.area`). Empty
/// on purpose: the area declares no tool, so `routeAppTool` never calls it.
/// The Meetings voice package fills this file. Voice must not read meetings
/// in version 1.
extension VoiceToolExecutor {
    static func runMeetingTool(
        _ name: String, arguments: [String: Any], host: any VoiceToolHost
    ) async -> VoiceToolOutcome {
        failure("unknown_tool", unknownToolMessage)
    }
}
