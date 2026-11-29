import Foundation
import Testing

@testable import RafuApp

/// Regression: the sign-in process ended at once (status 127) and the sheet
/// said only "The sign-in did not complete." with an empty pane. The footer
/// now also names the exit status, so the user sees why.
@Suite("Agent profile sign-in exit line")
struct AgentProfileSignInExitTests {
    @Test("A process that has not ended has no exit line")
    func notEnded() {
        #expect(AgentProfileSignInExit.line(for: .idle) == nil)
        #expect(AgentProfileSignInExit.line(for: .running) == nil)
        #expect(AgentProfileSignInExit.line(for: .bell) == nil)
    }

    @Test("A natural exit names its exit code, decoded from the raw wait status")
    func exitCode() {
        // `exit 127` arrives from SwiftTerm as 127 << 8.
        #expect(
            AgentProfileSignInExit.line(for: .exited(code: 127 << 8))
                == "The process ended with status 127.")
        #expect(
            AgentProfileSignInExit.line(for: .exited(code: 3 << 8))
                == "The process ended with status 3.")
        #expect(
            AgentProfileSignInExit.line(for: .exited(code: 0))
                == "The process ended with status 0.")
    }

    @Test("A process ended by a signal names the signal")
    func signal() {
        #expect(
            AgentProfileSignInExit.line(for: .exited(code: 9))
                == "The process ended with signal 9.")
    }

    /// A live pty cannot mount in the parallel suite (the forkpty hang), so
    /// this pins the source contract; the mount itself was verified by hand
    /// with a pty child (the last text stayed after a quick exit).
    @Test("The sheet's terminal keeps its last text after the process ends")
    func paneKeepsExitedContent() throws {
        var directory = URL(fileURLWithPath: "\(#filePath)").deletingLastPathComponent()
        while !FileManager.default.fileExists(
            atPath: directory.appending(path: "Package.swift").path), directory.path != "/"
        {
            directory = directory.deletingLastPathComponent()
        }
        let sheet = try String(
            contentsOf: directory.appending(
                path: "Sources/RafuApp/AgentProfiles/AgentProfileSignInSheet.swift"),
            encoding: .utf8)
        let host = try String(
            contentsOf: directory.appending(
                path: "Sources/RafuApp/Terminal/EditorTerminalTabContent.swift"),
            encoding: .utf8)
        #expect(sheet.contains("keepsExitedContent: true"))
        #expect(host.contains("if keepsExitedContent, controller.showsShellExitedOverlay"))
    }

    @Test("A stop by the user has no code")
    func stopped() {
        #expect(
            AgentProfileSignInExit.line(for: .exited(code: nil)) == "The process was stopped.")
    }
}
