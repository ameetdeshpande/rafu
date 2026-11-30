import Foundation
import RafuCore

/// Rafu Lightning only. When the Claude usage answer has no 5-hour, weekly
/// or model lane (an organisation account whose `/usage` shows only a
/// monthly credit), this writes the answer's SHAPE so the credit fields can
/// be verified before Rafu reads them. Keys, numbers, booleans and nulls
/// are kept; every string becomes `"<string N>"` except an ISO 8601 date
/// or a three-letter upper-case code (a currency). No token, header or
/// e-mail is written. The release app never writes this file.
nonisolated enum ClaudeUsageShapeDiagnostic {
    static let fileName = "claude-usage-shape.json"

    static func record(_ data: Data) {
        let identity = RafuAppIdentity.current
        guard identity.isLightning, let shape = redactedShape(data) else { return }
        let folder = identity.applicationSupportRoot().appending(
            path: "Diagnostics", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? shape.write(to: folder.appending(path: fileName), options: .atomic)
    }

    static func redactedShape(_ data: Data) -> Data? {
        guard
            let object = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed])
        else { return nil }
        return try? JSONSerialization.data(
            withJSONObject: redact(object),
            options: [.prettyPrinted, .sortedKeys, .fragmentsAllowed])
    }

    static func redact(_ value: Any) -> Any {
        switch value {
        case let dictionary as [String: Any]:
            return dictionary.mapValues(redact)
        case let array as [Any]:
            return array.map(redact)
        case let string as String:
            return isSafe(string) ? string : "<string \(string.count)>"
        default:
            return value
        }
    }

    private static func isSafe(_ string: String) -> Bool {
        if string.count == 3, string.allSatisfy({ $0.isASCII && $0.isUppercase }) { return true }
        return string.count <= 40 && UsageDateParsing.parseISO8601Fractional(string) != nil
    }
}
