import Foundation
import RafuCore

// The pure rules of the "Before you start" list on the start page. It
// states facts about the next recording. It does not check a permission:
// Rafu checks those when the recording starts.

/// One row of the list.
nonisolated struct MeetingsStartCheckRow: Hashable, Sendable, Identifiable {
    enum Kind: String, Hashable, Sendable {
        case callSound
        case microphone
        case text
    }

    /// What the link button of a row does.
    enum Action: Hashable, Sendable {
        /// Settings ▸ Meetings, where the microphone is chosen.
        case changeMicrophone
        /// The model download sheet.
        case downloadModel

        var title: String {
            switch self {
            case .changeMicrophone: "Change…"
            case .downloadModel: "Download…"
            }
        }

        var help: String {
            switch self {
            case .changeMicrophone: "Choose the microphone in Settings ▸ Meetings"
            case .downloadModel: "Download the speech model"
            }
        }
    }

    var kind: Kind
    var symbol: String
    /// "Call sound", "Microphone" or "Text".
    var title: String
    /// For example "MacBook Pro Microphone".
    var detail: String
    /// A second line that needs the user's attention, with a warning mark.
    var note: String?
    var action: Action?

    var id: Kind { kind }

    var needsAttention: Bool { note != nil }

    /// "Microphone: MacBook Pro Microphone. Warning: …".
    var accessibilityLabel: String {
        guard let note else { return "\(title): \(detail)" }
        return "\(title): \(detail). Warning: \(note)"
    }
}

nonisolated enum MeetingsStartChecklist {
    static let callSoundDetail = "The sound of this Mac"
    static let checkingDetail = "Checking…"
    static let noMicrophoneDetail = "None found"
    static let noMicrophoneNote = "Connect a microphone, or choose one in Settings ▸ Meetings."
    static let defaultTextDetail = "On this Mac."

    /// The three rows. `microphone` and `engineLine` are nil until they are
    /// read. `canDownload` is false when the build has no download sheet.
    static func rows(
        microphone: MeetingsMicrophoneSummary?, engineLine: MeetingsEngineLine?,
        canDownload: Bool
    ) -> [MeetingsStartCheckRow] {
        [
            MeetingsStartCheckRow(
                kind: .callSound, symbol: "speaker.wave.2", title: "Call sound",
                detail: callSoundDetail, note: nil, action: nil),
            microphoneRow(microphone),
            MeetingsStartCheckRow(
                kind: .text, symbol: "text.quote", title: "Text",
                detail: textDetail(engineLine), note: nil,
                action: engineLine?.offersDownload == true && canDownload ? .downloadModel : nil),
        ]
    }

    static func microphoneRow(_ microphone: MeetingsMicrophoneSummary?) -> MeetingsStartCheckRow {
        var row = MeetingsStartCheckRow(
            kind: .microphone, symbol: "mic", title: "Microphone", detail: checkingDetail,
            note: nil, action: .changeMicrophone)
        guard let microphone else { return row }
        if let name = microphone.name, !name.isEmpty {
            row.detail = name
            if microphone.isHeadset {
                row.note = MeetingsLiveWarning.headsetMicrophone.message
            }
        } else {
            row.detail = noMicrophoneDetail
            row.note = noMicrophoneNote
        }
        return row
    }

    /// The engine line with its "Text: " start taken out, since the row has
    /// the title "Text": "WhisperKit, on this Mac."
    static func textDetail(_ line: MeetingsEngineLine?) -> String {
        guard let text = line?.text, !text.isEmpty else { return defaultTextDetail }
        let prefix = "Text: "
        return text.hasPrefix(prefix) ? String(text.dropFirst(prefix.count)) : text
    }
}
