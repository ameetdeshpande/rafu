import Foundation
import Testing

@testable import RafuApp

struct ClaudeUsageShapeDiagnosticTests {
    @Test func keepsKeysNumbersDatesAndCurrencyButHidesText() throws {
        let raw = """
            {"extra_usage":{"is_enabled":true,"monthly_limit":15000,"used_credits":0,
            "currency":"USD","resets_at":"2026-12-01T00:00:00.000Z"},
            "five_hour":null,"org":{"name":"Secret Org","email":"a@b.example"},
            "items":["sk-ant-oat01-SECRET"]}
            """
        let data = try #require(ClaudeUsageShapeDiagnostic.redactedShape(Data(raw.utf8)))
        let text = try #require(String(data: data, encoding: .utf8))
        #expect(text.contains("\"monthly_limit\" : 15000"))
        #expect(text.contains("\"used_credits\" : 0"))
        #expect(text.contains("\"is_enabled\" : true"))
        #expect(text.contains("\"USD\""))
        #expect(text.contains("2026-12-01T00:00:00.000Z"))
        #expect(text.contains("\"five_hour\" : null"))
        #expect(!text.contains("Secret Org"))
        #expect(!text.contains("a@b.example"))
        #expect(!text.contains("sk-ant"))
        #expect(text.contains("<string 10>"))
    }

    @Test func invalidJSONWritesNothing() {
        #expect(ClaudeUsageShapeDiagnostic.redactedShape(Data("not json".utf8)) == nil)
    }
}
