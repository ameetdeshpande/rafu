import Foundation
import RafuCore
import Testing

@testable import RafuApp

@Suite("Meetings start page: the Before you start list")
struct MeetingsStartChecklistTests {
    @Test("Three rows in a fixed order: call sound, microphone, text")
    func order() {
        let rows = MeetingsStartChecklist.rows(
            microphone: nil, engineLine: nil, canDownload: true)
        #expect(rows.map(\.kind) == [.callSound, .microphone, .text])
        #expect(rows.map(\.title) == ["Call sound", "Microphone", "Text"])
        #expect(rows[0].detail == "The sound of this Mac")
        #expect(rows[0].action == nil)
        let noAttention = rows.allSatisfy { !$0.needsAttention }
        #expect(noAttention)
    }

    @Test("Before the microphone is read the row says so, with no warning")
    func microphoneNotReadYet() {
        let row = MeetingsStartChecklist.microphoneRow(nil)
        #expect(row.detail == "Checking…")
        #expect(row.note == nil)
        #expect(row.action == .changeMicrophone)
        #expect(row.accessibilityLabel == "Microphone: Checking…")
    }

    @Test("A named microphone shows its name; a headset microphone adds the warning")
    func microphoneNames() {
        let builtIn = MeetingsStartChecklist.microphoneRow(
            MeetingsMicrophoneSummary(name: "MacBook Pro Microphone", isHeadset: false))
        #expect(builtIn.detail == "MacBook Pro Microphone")
        #expect(!builtIn.needsAttention)

        let headset = MeetingsStartChecklist.microphoneRow(
            MeetingsMicrophoneSummary(name: "AirPods Pro", isHeadset: true))
        #expect(headset.detail == "AirPods Pro")
        #expect(headset.note == MeetingsLiveWarning.headsetMicrophone.message)
        #expect(headset.needsAttention)
        #expect(
            headset.accessibilityLabel
                == "Microphone: AirPods Pro. Warning: \(MeetingsLiveWarning.headsetMicrophone.message)"
        )
    }

    @Test("No microphone: the row says none was found and what to do")
    func noMicrophone() {
        for summary in [
            MeetingsMicrophoneSummary(name: nil, isHeadset: false),
            MeetingsMicrophoneSummary(name: "", isHeadset: true),
        ] {
            let row = MeetingsStartChecklist.microphoneRow(summary)
            #expect(row.detail == "None found")
            #expect(row.note == MeetingsStartChecklist.noMicrophoneNote)
            #expect(row.action == .changeMicrophone)
        }
    }

    @Test("The text row drops the start of the engine line and offers Download only when it can")
    func textRow() {
        let ready = MeetingsEngineLine(
            text: "Text: WhisperKit, on this Mac.", offersDownload: false)
        let needsModel = MeetingsEngineLine(
            text: "Text: Apple speech, on this Mac.", offersDownload: true)
        #expect(MeetingsStartChecklist.textDetail(ready) == "WhisperKit, on this Mac.")
        #expect(MeetingsStartChecklist.textDetail(nil) == "On this Mac.")
        #expect(
            MeetingsStartChecklist.textDetail(MeetingsEngineLine(text: "", offersDownload: false))
                == "On this Mac.")
        #expect(
            MeetingsStartChecklist.textDetail(
                MeetingsEngineLine(text: "Other words", offersDownload: false)) == "Other words")

        func textAction(_ line: MeetingsEngineLine?, canDownload: Bool)
            -> MeetingsStartCheckRow.Action?
        {
            MeetingsStartChecklist.rows(
                microphone: nil, engineLine: line, canDownload: canDownload
            ).last?.action
        }
        #expect(textAction(ready, canDownload: true) == nil)
        #expect(textAction(needsModel, canDownload: true) == .downloadModel)
        #expect(textAction(needsModel, canDownload: false) == nil)
        #expect(textAction(nil, canDownload: true) == nil)
    }

    @Test("The engine line of the window still starts with the words the row drops")
    func enginePrefixContract() {
        let line = MeetingsWindowPresentation.engineLine(
            preference: .appleSpeech, availability: [.appleSpeech: .ready])
        #expect(line.text.hasPrefix("Text: "))
        #expect(MeetingsStartChecklist.textDetail(line) == "Apple speech, on this Mac.")
    }

    @Test("Each link button has a title and help text")
    func actions() {
        #expect(MeetingsStartCheckRow.Action.changeMicrophone.title == "Change…")
        #expect(MeetingsStartCheckRow.Action.downloadModel.title == "Download…")
        #expect(!MeetingsStartCheckRow.Action.changeMicrophone.help.isEmpty)
        #expect(!MeetingsStartCheckRow.Action.downloadModel.help.isEmpty)
    }
}
