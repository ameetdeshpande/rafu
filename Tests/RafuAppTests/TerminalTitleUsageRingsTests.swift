import Foundation
import SwiftUI
import Testing

@testable import RafuApp

// Synthetic values only: no test here reads `~`, the network, or a Keychain.

private typealias Layout = TerminalTitleRingsLayout

private func resolve(_ width: Double, returns: Bool = false, scale: Double = 1, on: Bool = true)
    -> Layout
{
    Layout.resolve(headerWidth: width, showsReturnToBoard: returns, scale: scale, isOn: on)
}

@Suite("Terminal title usage rings")
struct TerminalTitleUsageRingsTests {
    @Test func dropOrderWithoutReturnToBoard() {
        #expect(resolve(320) == .hidden)
        #expect(resolve(379) == .hidden)
        #expect(resolve(380) == .rings)
        #expect(resolve(439) == .rings)
        #expect(resolve(440) == .ringsAndText)
        #expect(resolve(499) == .ringsAndText)
        #expect(resolve(500) == .ringsAndText)
    }

    @Test func dropOrderWithReturnToBoard() {
        for width in [320.0, 379, 380, 439, 440, 499] {
            #expect(resolve(width, returns: true) == .hidden)
        }
        #expect(resolve(500, returns: true) == .ringsAndText)
    }

    @Test func zoomedOutBoardHidesRings() {
        for width in [320.0, 379, 380, 440, 500] {
            #expect(resolve(width, scale: 0.74) == .hidden)
        }
        #expect(resolve(500, scale: 0.75) != .hidden)
    }

    @Test func switchOffHidesRings() {
        for width in [320.0, 380, 440, 500, 800] {
            #expect(resolve(width, on: false) == .hidden)
        }
    }

    @Test func twoRingsFitAtSixteenPoints() {
        let diameters = RafuProgressRing.diameters(count: 2, size: 16, lineWidth: 2, gap: 1)
        #expect(diameters == [16, 10])
    }

    @Test func valueParts() {
        let five = TerminalTitleUsageRingsValue(fiveHourUsedPercent: 10)
        #expect(five.hasAccountRings)
        #expect(!five.hasTerminalRing)
        #expect(!five.isEmpty)
        let weekly = TerminalTitleUsageRingsValue(weeklyUsedPercent: 10)
        #expect(weekly.hasAccountRings)
        let terminal = TerminalTitleUsageRingsValue(terminalSharePercent: 0)
        #expect(terminal.hasTerminalRing)
        #expect(!terminal.hasAccountRings)
        #expect(!terminal.isEmpty)
        #expect(TerminalTitleUsageRingsValue().isEmpty)
        #expect(TerminalTitleUsageRingsValue(accountName: "Work").isEmpty)
    }

    @Test func nonFinitePercentCountsAsAbsent() {
        let value = TerminalTitleUsageRingsValue(
            fiveHourUsedPercent: .nan, weeklyUsedPercent: .infinity,
            terminalSharePercent: -.infinity)
        #expect(!value.hasAccountRings)
        #expect(!value.hasTerminalRing)
        #expect(value.isEmpty)
        #expect(value.warningPercent == nil)
        #expect(TerminalTitleRingsLayout.accessibilityValue(for: value) == "")
    }

    @Test func warningPercentUsesTheLargerWindowAtTheThreshold() {
        #expect(TerminalTitleUsageRingsValue(fiveHourUsedPercent: 79.9).warningPercent == nil)
        #expect(TerminalTitleUsageRingsValue(fiveHourUsedPercent: 80).warningPercent == 80)
        #expect(
            TerminalTitleUsageRingsValue(fiveHourUsedPercent: 10, weeklyUsedPercent: 96)
                .warningPercent == 96)
        #expect(TerminalTitleUsageRingsValue(terminalSharePercent: 99).warningPercent == nil)
    }

    @Test func accessibilityValueWithAllValues() {
        let value = TerminalTitleUsageRingsValue(
            accountName: "Personal", fiveHourUsedPercent: 42, weeklyUsedPercent: 18,
            terminalSharePercent: 31)
        #expect(
            Layout.accessibilityValue(for: value)
                == "Personal account. 5-hour limit 42 percent used. Weekly limit 18 percent used. This terminal: about 31 percent of this account's tokens in the 5-hour window, estimate."
        )
    }

    @Test func accessibilityValueLeavesOutAbsentParts() {
        let noName = TerminalTitleUsageRingsValue(
            fiveHourUsedPercent: 41.6, weeklyUsedPercent: 18.4, terminalSharePercent: 30.5)
        #expect(
            Layout.accessibilityValue(for: noName)
                == "5-hour limit 42 percent used. Weekly limit 18 percent used. This terminal: about 31 percent of this account's tokens in the 5-hour window, estimate."
        )
        let noShare = TerminalTitleUsageRingsValue(
            accountName: "Personal", fiveHourUsedPercent: 42, weeklyUsedPercent: 18)
        #expect(
            Layout.accessibilityValue(for: noShare)
                == "Personal account. 5-hour limit 42 percent used. Weekly limit 18 percent used.")
        let noAccount = TerminalTitleUsageRingsValue(
            accountName: "Personal", terminalSharePercent: 31)
        #expect(
            Layout.accessibilityValue(for: noAccount)
                == "Personal account. This terminal: about 31 percent of this account's tokens in the 5-hour window, estimate."
        )
    }

    @Test func accessibilityValueEndsWithWarning() {
        let value = TerminalTitleUsageRingsValue(
            accountName: "Personal", fiveHourUsedPercent: 96, weeklyUsedPercent: 18)
        #expect(
            Layout.accessibilityValue(for: value)
                == "Personal account. 5-hour limit 96 percent used. Weekly limit 18 percent used. Warning."
        )
    }

    @Test func preferenceDefaultsOnAndReadsStoredValue() throws {
        let suite = TestDefaultsSuite.name("TerminalTitleRingsPreferenceTests")
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { TestDefaultsSuite.remove(suite) }
        #expect(TerminalTitleRingsPreference.key == "usage.terminalTitleRings")
        #expect(TerminalTitleRingsPreference.isOn(defaults))
        defaults.set(false, forKey: TerminalTitleRingsPreference.key)
        #expect(!TerminalTitleRingsPreference.isOn(defaults))
        defaults.set(true, forKey: TerminalTitleRingsPreference.key)
        #expect(TerminalTitleRingsPreference.isOn(defaults))
    }

    @Test func preferenceOverrideWins() throws {
        let suite = TestDefaultsSuite.name("TerminalTitleRingsPreferenceTests")
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { TestDefaultsSuite.remove(suite) }
        defaults.set(true, forKey: TerminalTitleRingsPreference.key)
        let off = TerminalTitleRingsPreference.TestSwitch(false)
        TerminalTitleRingsPreference.$override.withValue(off) {
            #expect(!TerminalTitleRingsPreference.isOn(defaults))
            off.isOn = true
            #expect(TerminalTitleRingsPreference.isOn(defaults))
        }
    }
}
