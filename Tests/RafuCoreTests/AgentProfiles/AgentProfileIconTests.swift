import Foundation
import Testing

@testable import RafuCore

@Suite("Agent profile icon")
struct AgentProfileIconTests {
    @Test("A valid symbol, with and without a tint")
    func validSymbol() {
        #expect(AgentProfileIcon(kind: .symbol, value: "briefcase.fill") != nil)
        #expect(AgentProfileIcon(kind: .symbol, value: "gauge.with.dots.needle.67percent") != nil)
        for tint in AgentProfileIcon.tintPresets + ["#1A2B3C", "#000000", "#FFFFFF"] {
            #expect(AgentProfileIcon(kind: .symbol, value: "star.fill", tint: tint)?.tint == tint)
        }
    }

    @Test("A valid emoji has one grapheme and no tint")
    func validEmoji() {
        for emoji in ["😀", "❤️", "✌️", "🚀", "⚡"] {
            #expect(AgentProfileIcon(kind: .emoji, value: emoji) != nil, "\(emoji)")
        }
    }

    @Test("A bad symbol is refused")
    func badSymbol() {
        #expect(AgentProfileIcon(kind: .symbol, value: "") == nil)
        #expect(AgentProfileIcon(kind: .symbol, value: "star fill") == nil)
        #expect(AgentProfileIcon(kind: .symbol, value: "../star") == nil)
        #expect(AgentProfileIcon(kind: .symbol, value: "star/fill") == nil)
        #expect(AgentProfileIcon(kind: .symbol, value: "star-fill") == nil)
        #expect(AgentProfileIcon(kind: .symbol, value: "ｓtar") == nil)
        let longest = String(repeating: "a", count: 100)
        #expect(AgentProfileIcon(kind: .symbol, value: longest) != nil)
        #expect(AgentProfileIcon(kind: .symbol, value: longest + "a") == nil)
    }

    @Test("A bad emoji is refused")
    func badEmoji() {
        #expect(AgentProfileIcon(kind: .emoji, value: "") == nil)
        #expect(AgentProfileIcon(kind: .emoji, value: "😀😀") == nil)
        #expect(AgentProfileIcon(kind: .emoji, value: "a") == nil)
        #expect(AgentProfileIcon(kind: .emoji, value: "1") == nil)
        #expect(AgentProfileIcon(kind: .emoji, value: "あ") == nil)
        #expect(AgentProfileIcon(kind: .emoji, value: "star.fill") == nil)
    }

    @Test("An emoji takes no tint")
    func emojiTint() {
        #expect(AgentProfileIcon(kind: .emoji, value: "😀", tint: "accent") == nil)
        let emoji = AgentProfileIcon(kind: .emoji, value: "😀")
        #expect(emoji?.withTint("#112233") == nil)
        #expect(emoji?.withTint(nil) == emoji)
    }

    @Test("A bad tint is refused")
    func badTint() {
        for tint in ["", "red", "#abcdef", "#ABC", "ABCDEF", "#ABCDEFG", "#12345G", "#1234567"] {
            #expect(
                AgentProfileIcon(kind: .symbol, value: "star.fill", tint: tint) == nil, "\(tint)")
        }
    }

    @Test("withTint changes only the tint")
    func withTint() throws {
        let icon = try #require(AgentProfileIcon(kind: .symbol, value: "star.fill"))
        let tinted = try #require(icon.withTint("success"))
        #expect(tinted.value == "star.fill")
        #expect(tinted.tint == "success")
        #expect(tinted.withTint(nil) == icon)
        #expect(icon.withTint("nope") == nil)
    }

    @Test("A Codable round trip keeps the value")
    func roundTrip() throws {
        let icons = [
            AgentProfileIcon(kind: .symbol, value: "bolt.fill", tint: "#A1B2C3"),
            AgentProfileIcon(kind: .symbol, value: "bolt.fill"),
            AgentProfileIcon(kind: .emoji, value: "🚀"),
        ].compactMap { $0 }
        #expect(icons.count == 3)
        for icon in icons {
            let data = try JSONEncoder().encode(icon)
            #expect(try JSONDecoder().decode(AgentProfileIcon.self, from: data) == icon)
        }
    }

    @Test("A decode of a bad value throws")
    func badDecode() {
        let bad = [
            #"{"kind":"symbol","value":"a b"}"#,
            ##"{"kind":"symbol","value":"star.fill","tint":"#abcdef"}"##,
            #"{"kind":"emoji","value":"😀","tint":"accent"}"#,
            #"{"kind":"emoji","value":"ab"}"#,
            #"{"kind":"photo","value":"x"}"#,
            #"{"kind":"symbol"}"#,
        ]
        for json in bad {
            #expect(throws: (any Error).self, "\(json)") {
                try JSONDecoder().decode(AgentProfileIcon.self, from: Data(json.utf8))
            }
        }
    }

    @Test("The fallback is valid")
    func fallback() {
        let icon = AgentProfileIcon.fallback
        #expect(icon.kind == .symbol)
        #expect(icon.value == "person.crop.circle")
        #expect(icon.tint == nil)
        #expect(AgentProfileIcon(kind: icon.kind, value: icon.value, tint: icon.tint) == icon)
    }
}
