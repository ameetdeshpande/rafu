import Foundation
import Testing

@testable import RafuCore

private let home = "/Users/tester"

private func profile(
    _ kind: AgentProfileKind = .claude, name: String = "Work",
    folder: String = "/Users/tester/.claude-work",
    cleans: Bool = true
) -> AgentProfile {
    AgentProfile(
        kind: kind, name: name, configDirectory: folder, cleansProviderVariables: cleans)
}

private func folderResult(
    _ text: String, kind: AgentProfileKind = .claude, roots: [String] = [],
    existing: [AgentProfile] = [], excluding: UUID? = nil, exists: Bool = true
) -> Result<String, AgentProfileValidation.Problem> {
    AgentProfileValidation.folder(
        text, kind: kind, home: home, workspaceRoots: roots, existing: existing,
        excluding: excluding, isDirectory: { _ in exists })
}

@Suite("Agent profile validation")
struct AgentProfileValidationTests {
    @Test("A name is trimmed and kept")
    func nameTrimmed() {
        #expect(
            AgentProfileValidation.name("  Work  ", kind: .claude, existing: [], excluding: nil)
                == .success("Work"))
    }

    @Test("A name that is empty, too long, or has a control character is refused")
    func nameRefusals() {
        func result(_ text: String) -> Result<String, AgentProfileValidation.Problem> {
            AgentProfileValidation.name(text, kind: .claude, existing: [], excluding: nil)
        }
        #expect(result("   ") == .failure(.nameEmpty))
        #expect(result(String(repeating: "a", count: 41)) == .failure(.nameTooLong))
        #expect(
            result(String(repeating: "a", count: 40)) == .success(String(repeating: "a", count: 40))
        )
        #expect(result("Two\nlines") == .failure(.nameNotOneLine))
        #expect(result("Tab\there") == .failure(.nameNotOneLine))
        #expect(result("Bell\u{07}") == .failure(.nameNotOneLine))
        #expect(result("Line\u{2028}break") == .failure(.nameNotOneLine))
    }

    @Test("A name is unique within its kind, without regard to case")
    func nameDuplicate() {
        let existing = [profile(.claude, name: "Work")]
        #expect(
            AgentProfileValidation.name("WORK", kind: .claude, existing: existing, excluding: nil)
                == .failure(.nameInUse))
        #expect(
            AgentProfileValidation.name("work", kind: .codex, existing: existing, excluding: nil)
                == .success("work"))
        #expect(
            AgentProfileValidation.name(
                "work", kind: .claude, existing: existing, excluding: existing[0].id)
                == .success("work"))
    }

    @Test("A relative folder is refused")
    func folderRelative() {
        #expect(
            AgentProfileValidation.normalizedFolder("work", home: home)
                == .failure(.folderNotAbsolute))
        #expect(
            AgentProfileValidation.normalizedFolder("~work", home: home)
                == .failure(.folderNotAbsolute))
        #expect(
            AgentProfileValidation.normalizedFolder("", home: home) == .failure(.folderNotAbsolute))
    }

    @Test("A leading ~/ expands once and end slashes go")
    func folderExpansion() {
        #expect(
            AgentProfileValidation.normalizedFolder("~/x", home: home)
                == .success("/Users/tester/x"))
        #expect(
            AgentProfileValidation.normalizedFolder("~/x///", home: home)
                == .success("/Users/tester/x"))
        #expect(
            AgentProfileValidation.normalizedFolder("~/~/x", home: "/Users/tester/")
                == .success("/Users/tester/~/x"))
    }

    @Test("The default account folders, the home folder and root are refused")
    func folderReserved() {
        #expect(
            AgentProfileValidation.normalizedFolder("~/.claude", home: home)
                == .failure(.folderIsDefaultAccount))
        #expect(
            AgentProfileValidation.normalizedFolder("~/.codex/", home: home)
                == .failure(.folderIsDefaultAccount))
        #expect(
            AgentProfileValidation.normalizedFolder("/Users/tester/.claude", home: home)
                == .failure(.folderIsDefaultAccount))
        #expect(
            AgentProfileValidation.normalizedFolder("~", home: home) == .failure(.folderIsHome))
        #expect(
            AgentProfileValidation.normalizedFolder("/Users/tester/", home: home)
                == .failure(.folderIsHome))
        #expect(AgentProfileValidation.normalizedFolder("/", home: home) == .failure(.folderIsRoot))
        #expect(
            AgentProfileValidation.normalizedFolder("///", home: home) == .failure(.folderIsRoot))
    }

    @Test("A control character or more than 1,024 bytes is refused")
    func folderLimits() {
        #expect(
            AgentProfileValidation.normalizedFolder("/a\nb", home: home)
                == .failure(.folderHasControlCharacter))
        let longest = "/" + String(repeating: "a", count: 1_023)
        #expect(AgentProfileValidation.normalizedFolder(longest, home: home) == .success(longest))
        let tooLong = "/" + String(repeating: "a", count: 1_024)
        #expect(
            AgentProfileValidation.normalizedFolder(tooLong, home: home) == .failure(.folderTooLong)
        )
    }

    @Test("A link is not resolved and nothing else changes")
    func folderKeepsText() throws {
        let root = FileManager.default.temporaryDirectory
            .appending(path: "rafu-profile-link-\(UUID().uuidString)", directoryHint: .isDirectory)
        let target = root.appending(path: "real", directoryHint: .isDirectory)
        let link = root.appending(path: "link")
        try FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
        #expect(
            AgentProfileValidation.normalizedFolder(link.path, home: home) == .success(link.path))
        #expect(
            AgentProfileValidation.normalizedFolder("/Users/tester/My Folder/", home: home)
                == .success("/Users/tester/My Folder"))
        #expect(
            AgentProfileValidation.normalizedFolder("/Users/Tester/X", home: home)
                == .success("/Users/Tester/X"))
    }

    @Test("A folder must exist and be a folder")
    func folderMissing() {
        #expect(folderResult("~/x", exists: false) == .failure(.folderNotFound))
        #expect(folderResult("~/x") == .success("/Users/tester/x"))
    }

    @Test("A folder inside a workspace root is refused; a sibling is not")
    func folderWorkspace() {
        #expect(
            folderResult("/work/repo/.claude-x", roots: ["/work/repo"])
                == .failure(.folderInWorkspace))
        #expect(folderResult("/work/repo", roots: ["/work/repo/"]) == .failure(.folderInWorkspace))
        #expect(
            folderResult("/work/repo-two/x", roots: ["/work/repo"]) == .success("/work/repo-two/x"))
    }

    @Test("A folder that another profile of the kind uses is refused")
    func folderInUse() {
        let existing = [profile(.claude, folder: "/Users/tester/.claude-work")]
        #expect(
            folderResult("~/.claude-work/", existing: existing) == .failure(.folderInUse))
        #expect(folderResult("~/.claude-work", kind: .codex, existing: existing).isSuccess)
        #expect(
            folderResult("~/.claude-work", existing: existing, excluding: existing[0].id).isSuccess)
    }
}

extension Result {
    fileprivate var isSuccess: Bool {
        if case .success = self { true } else { false }
    }
}

@Suite("Agent profile environment")
struct AgentProfileEnvironmentTests {
    private static let removedNames: [(AgentProfileKind, String)] = AgentProfileKind.allCases
        .flatMap { kind in kind.removedVariables.map { (kind, $0) } }

    @Test("The fixed remove lists are the ones in the decision")
    func fixedLists() {
        #expect(
            AgentProfileKind.claude.removedVariables == [
                "ANTHROPIC_BASE_URL", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_API_KEY",
                "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_OAUTH_TOKEN",
            ])
        #expect(
            AgentProfileKind.codex.removedVariables == [
                "OPENAI_API_KEY", "CODEX_API_KEY", "OPENAI_BASE_URL",
            ])
    }

    @Test("Each removed name is removed, and the folder variable is set", arguments: removedNames)
    func removesName(kind: AgentProfileKind, name: String) {
        let input = [name: "secret", "KEEP": "1"]
        let output = AgentProfileEnvironment.apply(
            profile(kind, folder: "/Users/tester/p"), to: input)
        #expect(output[name] == nil)
        #expect(output["KEEP"] == "1")
        #expect(output[kind.folderVariable] == "/Users/tester/p")
    }

    @Test("With the switch off nothing is removed")
    func switchOff() {
        var input: [String: String] = [:]
        for name in AgentProfileKind.claude.removedVariables { input[name] = "x" }
        let output = AgentProfileEnvironment.apply(profile(.claude, cleans: false), to: input)
        for name in AgentProfileKind.claude.removedVariables { #expect(output[name] == "x") }
        #expect(output["CLAUDE_CONFIG_DIR"] == "/Users/tester/.claude-work")
    }

    @Test("Other variables do not change")
    func othersKept() {
        let input = [
            "PATH": "/usr/bin", "HOME": "/Users/tester", "RAFU_CANVAS_TOKEN": "t",
            "ANTHROPIC_MODEL": "m",
        ]
        let output = AgentProfileEnvironment.apply(profile(.claude), to: input)
        for (key, value) in input { #expect(output[key] == value) }
        #expect(output.count == input.count + 1)
    }

    @Test("A Claude Code profile does not set or remove CODEX_HOME, and the reverse")
    func otherKind() {
        let withCodex = AgentProfileEnvironment.apply(
            profile(.claude), to: ["CODEX_HOME": "/codex", "OPENAI_API_KEY": "k"])
        #expect(withCodex["CODEX_HOME"] == "/codex")
        #expect(withCodex["OPENAI_API_KEY"] == "k")
        let without = AgentProfileEnvironment.apply(profile(.claude), to: [:])
        #expect(without["CODEX_HOME"] == nil)
        let withClaude = AgentProfileEnvironment.apply(
            profile(.codex, folder: "/c"), to: ["CLAUDE_CONFIG_DIR": "/claude"])
        #expect(withClaude["CLAUDE_CONFIG_DIR"] == "/claude")
        #expect(withClaude["CODEX_HOME"] == "/c")
    }
}

@Suite("Agent profile discovery and folder names")
struct AgentProfileDiscoveryTests {
    @Test("Folders with a dash and a suffix are candidates")
    func candidates() {
        let found = AgentProfileDiscovery.candidates(homeEntryNames: [
            ".claude", ".claude.json", ".claude.json.backup", ".codex", ".claude-", ".codex-",
            ".claude-personal", ".codex-work", "Documents", ".claudeX", ".claude-a-b",
        ])
        #expect(
            found == [
                .init(kind: .claude, folderName: ".claude-a-b", suggestedName: "A-b"),
                .init(kind: .claude, folderName: ".claude-personal", suggestedName: "Personal"),
                .init(kind: .codex, folderName: ".codex-work", suggestedName: "Work"),
            ])
    }

    @Test("The suggested folder name is a slug")
    func folderName() {
        #expect(AgentProfileFolderName.suggested(kind: .claude, name: "Work") == ".claude-work")
        #expect(
            AgentProfileFolderName.suggested(kind: .codex, name: "  My  Team / 2 ")
                == ".codex-my-team-2")
        #expect(AgentProfileFolderName.suggested(kind: .claude, name: "---") == ".claude-profile")
        #expect(AgentProfileFolderName.suggested(kind: .claude, name: "") == ".claude-profile")
        #expect(AgentProfileFolderName.suggested(kind: .claude, name: "Ünï") == ".claude-n")
    }
}

@Suite("Agent profile coding")
struct AgentProfileCodingTests {
    @Test("A stored value with only the first four fields decodes with defaults")
    func oldValue() throws {
        let id = UUID()
        let json = """
            {"id":"\(id.uuidString)","kind":"codex","name":"Old","configDirectory":"/x"}
            """
        let decoded = try JSONDecoder().decode(AgentProfile.self, from: Data(json.utf8))
        #expect(decoded.id == id)
        #expect(decoded.kind == .codex)
        #expect(decoded.cleansProviderVariables)
        #expect(decoded.expectedSignIn == nil)
        #expect(!decoded.createdByRafu)
    }

    @Test("A value round-trips, and unknown keys are ignored")
    func roundTrip() throws {
        let original = AgentProfile(
            kind: .claude, name: "N", configDirectory: "/y", cleansProviderVariables: false,
            expectedSignIn: .singleSignOn, createdByRafu: true)
        let data = try JSONEncoder().encode(original)
        #expect(try JSONDecoder().decode(AgentProfile.self, from: data) == original)
        var object = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        object["futureField"] = 3
        let extended = try JSONSerialization.data(withJSONObject: object)
        #expect(try JSONDecoder().decode(AgentProfile.self, from: extended) == original)
    }

    @Test("The kind raw values are the bridge provider words")
    func rawValues() {
        #expect(AgentProfileKind.allCases.map(\.rawValue) == ["claude", "codex"])
        #expect(AgentProfileKind.claude.folderVariable == "CLAUDE_CONFIG_DIR")
        #expect(AgentProfileKind.codex.folderVariable == "CODEX_HOME")
    }
}

@Suite("Agent profile icon field")
struct AgentProfileIconFieldTests {
    @Test("A stored profile with no icon key decodes with no icon, and an icon round-trips")
    func iconIsOptionalAndRoundTrips() throws {
        let old = Data(
            #"{"id":"6F9619FF-8B86-D011-B42D-00C04FC964FF","kind":"claude","name":"Personal","configDirectory":"/Users/x/.claude-personal"}"#
                .utf8)
        let decoded = try JSONDecoder().decode(AgentProfile.self, from: old)
        #expect(decoded.icon == nil)
        #expect(
            !String(decoding: try JSONEncoder().encode(decoded), as: UTF8.self).contains("icon"))

        var withIcon = decoded
        withIcon.icon = AgentProfileIcon.fallback
        let again = try JSONDecoder().decode(
            AgentProfile.self, from: try JSONEncoder().encode(withIcon))
        #expect(again.icon == AgentProfileIcon.fallback)
        #expect(again == withIcon)
    }
}
