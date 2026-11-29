import Foundation
import Testing

@testable import RafuCore

/// The matcher, the gate and the watch for the Antigravity CLI (`agy`)
/// folder-trust dialog.
struct AntigravityTrustPromptTests {
    // MARK: Fixtures

    /// Transcribed from two screenshots of `agy` 1.5.20 (same layout in both).
    /// The exact column spacing is not known: the status row is right-aligned
    /// on screen, and the indents here are a guess. The matcher compares
    /// trimmed rows, so the spacing must not matter.
    private static let screenshot = [
        "Accessing workspace:",
        "",
        "/private/tmp/claude-501/scratch/agy-kit/work",
        "",
        "Do you trust the contents of this project?",
        "",
        "Antigravity CLI requires permission to read, edit, and execute files here.",
        "",
        "> Yes, I trust this folder",
        "  No, exit",
        "",
        "  ↑/↓ Navigate · enter Confirm",
        "                                                     auto · Gemini 4 Neon · high",
    ]

    /// The dialog laid into a terminal of `width` columns: rows padded with
    /// spaces (or NUL cells) to the width, the status row right-aligned, and
    /// shell output above it.
    private static func screen(width: Int, padding: Character = " ") -> [String] {
        let shell = ["$ agy -i 'Fix the tests'"]
        return shell
            + screenshot.map { row in
                let trimmed = row.trimmingCharacters(in: .whitespaces)
                if trimmed.hasPrefix("auto ·") {
                    let lead = max(0, width - trimmed.count)
                    return String(repeating: padding, count: lead) + trimmed
                }
                let indent = String(row.prefix { $0 == " " })
                let body = indent + trimmed
                return body + String(repeating: padding, count: max(0, width - body.count))
            }
    }

    /// Claude Code's own folder-trust dialog. It must never match.
    private static let claudeTrust = [
        " Accessing workspace:", "", " /Users/example/project", "",
        " Quick safety check: Is this a project you created or one you trust?", "",
        " ❯ 1. Yes, I trust this folder", "   2. No, exit", "",
        " Enter to confirm · Esc to cancel",
    ]

    // MARK: Matcher

    @Test func theTranscribedDialogMatches() {
        #expect(AntigravityTrustPrompt.matches(Self.screenshot))
    }

    @Test(arguments: [60, 80, 120])
    func theDialogMatchesAtEachWidth(width: Int) {
        #expect(AntigravityTrustPrompt.matches(Self.screen(width: width)))
    }

    @Test func nulCellsCountAsSpaces() {
        #expect(AntigravityTrustPrompt.matches(Self.screen(width: 80, padding: "\u{0}")))
    }

    @Test func otherSelectionGlyphsMatch() {
        for mark in ["❯", "›"] {
            var rows = Self.screenshot
            rows[8] = "\(mark) Yes, I trust this folder"
            #expect(AntigravityTrustPrompt.matches(rows))
        }
    }

    @Test func theDialogMatchesWithoutTheFooterOrTheStatusLine() {
        let bare = Array(Self.screenshot.prefix(10))
        #expect(AntigravityTrustPrompt.matches(bare))
        var noHint = Self.screenshot
        noHint.remove(at: 11)
        #expect(AntigravityTrustPrompt.matches(noHint))
        var noStatus = Self.screenshot
        noStatus.removeLast()
        #expect(AntigravityTrustPrompt.matches(noStatus))
    }

    @Test func theOtherOptionSelectedGivesNoMatch() {
        var rows = Self.screenshot
        rows[8] = "  Yes, I trust this folder"
        rows[9] = "> No, exit"
        #expect(!AntigravityTrustPrompt.matches(rows))
    }

    @Test func aCodeFenceInViewGivesNoMatch() {
        #expect(!AntigravityTrustPrompt.matches(["```text"] + Self.screenshot + ["```"]))
        #expect(!AntigravityTrustPrompt.matches(["~~~"] + Self.screenshot))
    }

    @Test func textAfterTheDialogGivesNoMatch() {
        #expect(!AntigravityTrustPrompt.matches(Self.screenshot + ["Run this command?"]))
        #expect(!AntigravityTrustPrompt.matches(Self.screenshot + ["$ "]))
        // A second status row is not the dialog's.
        #expect(!AntigravityTrustPrompt.matches(Self.screenshot + ["auto · Gemini 4 Neon · high"]))
        // The status line before the key hint is not the captured order.
        var swapped = Self.screenshot
        swapped.swapAt(11, 12)
        #expect(!AntigravityTrustPrompt.matches(swapped))
    }

    @Test func theDialogQuotedInAgentOutputGivesNoMatch() {
        // An agent explains the dialog in its answer: the rows do not start
        // with the mark, and other text follows.
        let quoted = [
            "● When agy starts in a new folder it shows \"Accessing workspace:\"",
            "  and asks \"Do you trust the contents of this project?\" with",
            "  the options > Yes, I trust this folder and No, exit.",
            "",
            "> ",
        ]
        #expect(!AntigravityTrustPrompt.matches(quoted))
        // Quoted rows that look right, followed by the agent's prompt row.
        let echoed = Self.screenshot.prefix(10) + ["", "● Done. Anything else?", "> "]
        #expect(!AntigravityTrustPrompt.matches(Array(echoed)))
    }

    @Test func missingPartsGiveNoMatch() {
        var noHeader = Self.screenshot
        noHeader[0] = ""
        #expect(!AntigravityTrustPrompt.matches(noHeader))
        var noTitle = Self.screenshot
        noTitle[4] = "Something else?"
        #expect(!AntigravityTrustPrompt.matches(noTitle))
        var noExit = Self.screenshot
        noExit[9] = "  Maybe later"
        #expect(!AntigravityTrustPrompt.matches(noExit))
        var twoSelected = Self.screenshot
        twoSelected.insert("> Yes, I trust this folder", at: 8)
        #expect(!AntigravityTrustPrompt.matches(twoSelected))
        #expect(!AntigravityTrustPrompt.matches([]))
    }

    @Test func claudeCodesTrustDialogGivesNoMatch() {
        #expect(!AntigravityTrustPrompt.matches(Self.claudeTrust))
        // And the Claude channel matcher does not take the agy dialog.
        #expect(!CanvasChannelPrompt.matches(Self.screenshot))
    }

    // MARK: Gate

    @Test func theGateNeedsTheSettingAndALaunchRecord() {
        #expect(
            AntigravityTrustPrompt.mayConfirm(settingOn: true, launchedByRafu: true, boardMode: nil)
        )
        #expect(
            !AntigravityTrustPrompt.mayConfirm(
                settingOn: false, launchedByRafu: true, boardMode: nil))
        #expect(
            !AntigravityTrustPrompt.mayConfirm(
                settingOn: true, launchedByRafu: false, boardMode: nil))
    }

    @Test func onABoardOnlyAllowAnswers() {
        #expect(
            AntigravityTrustPrompt.mayConfirm(
                settingOn: true, launchedByRafu: true, boardMode: .allow))
        for mode in [CanvasAgentControlMode.ask, .off] {
            #expect(
                !AntigravityTrustPrompt.mayConfirm(
                    settingOn: true, launchedByRafu: true, boardMode: mode))
        }
    }

    // MARK: Watch

    @Test func theWatchSendsOneReturnForTheAgyDialog() {
        var watch = CanvasChannelPromptWatch(
            startedAt: 0, matches: AntigravityTrustPrompt.matches, keepsWaiting: { _ in false })
        #expect(watch.advance(now: 1, lines: ["$ agy"], eligible: true) == .wait)
        #expect(watch.advance(now: 2, lines: Self.screenshot, eligible: true) == .sendReturn)
        #expect(watch.advance(now: 2.25, lines: Self.screenshot, eligible: true) == .wait)
        #expect(watch.advance(now: 2.5, lines: ["agy ready"], eligible: true) == .confirmed)
        #expect(watch.advance(now: 3, lines: Self.screenshot, eligible: true) == .stop)
    }

    @Test func theAgyWatchIgnoresTheClaudeDialogs() {
        var watch = CanvasChannelPromptWatch(
            startedAt: 0, matches: AntigravityTrustPrompt.matches, keepsWaiting: { _ in false })
        // Claude's folder trust neither matches nor extends the window.
        #expect(watch.advance(now: 1, lines: Self.claudeTrust, eligible: true) == .wait)
        #expect(
            watch.advance(
                now: CanvasChannelPromptWatch.window + 1, lines: Self.claudeTrust, eligible: true)
                == .stop)
        #expect(!watch.hasSentReturn)
    }
}
