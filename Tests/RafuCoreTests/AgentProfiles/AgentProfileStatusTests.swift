import Foundation
import Testing

@testable import RafuCore

private let folder = "/Users/tester/.claude-work"
private let reference = Date(timeIntervalSince1970: 1_800_000_000)

private func claude(
    _ json: String, exit: Int32 = 0, expected: String? = folder, email: Bool = false
) -> AgentProfileStatus {
    AgentProfileStatus.claude(
        output: Data(json.utf8), exitCode: exit, expectedFolder: expected, includesEmail: email,
        now: reference)
}

private func signedIn(
    extra: String = "", config: String = folder, method: String = "oauth",
    provider: String = "firstParty", plan: String = "max"
) -> String {
    """
    {"loggedIn":true,"authMethod":"\(method)","apiProvider":"\(provider)",\
    "email":"a@example.com","orgId":"org-123","orgName":"Example",\
    "subscriptionType":"\(plan)","configDirectory":"\(config)"\(extra)}
    """
}

@Suite("Agent profile status parsers")
struct AgentProfileStatusTests {
    @Test("The checked signed-out shape gives signed out")
    func signedOut() {
        let json = #"{"loggedIn":false,"authMethod":"none","apiProvider":"firstParty"}"#
        #expect(claude(json, exit: 1) == AgentProfileStatus(state: .signedOut))
    }

    @Test("A signed-in shape gives signed in with the Subscription word")
    func signedInShape() {
        #expect(
            claude(signedIn()) == AgentProfileStatus(state: .signedIn, kindWord: "Subscription"))
    }

    @Test("Claude Code 2.1.332 reports a subscription as claude.ai and Console as api_key")
    func currentAuthMethods() {
        let subscription = AgentProfileStatus(state: .signedIn, kindWord: "Subscription")
        #expect(claude(signedIn(method: "claude.ai")) == subscription)
        #expect(claude(signedIn(method: "claude.ai", plan: "enterprise")) == subscription)
        let console =
            #"{"loggedIn":true,"authMethod":"api_key","apiProvider":"firstParty","configDirectory":"\#(folder)"}"#
        #expect(claude(console) == AgentProfileStatus(state: .signedIn))
    }

    @Test("An unknown sign-in kind gives no kind word")
    func unknownKind() {
        #expect(
            claude(signedIn(method: "sso")) == AgentProfileStatus(state: .signedIn))
        #expect(
            claude(signedIn(provider: "bedrock")) == AgentProfileStatus(state: .signedIn))
        let noPlan =
            #"{"loggedIn":true,"authMethod":"oauth","apiProvider":"firstParty","configDirectory":"\#(folder)"}"#
        #expect(claude(noPlan) == AgentProfileStatus(state: .signedIn))
    }

    @Test("A different folder gives folder not confirmed; no expected folder skips the test")
    func folderMismatch() {
        #expect(
            claude(signedIn(config: "/elsewhere")) == AgentProfileStatus(state: .folderNotConfirmed)
        )
        #expect(
            claude(signedIn(config: folder + "/"))
                == AgentProfileStatus(state: .signedIn, kindWord: "Subscription"))
        #expect(
            claude(signedIn(config: "/elsewhere"), expected: nil)
                == AgentProfileStatus(state: .signedIn, kindWord: "Subscription"))
        let missing = #"{"loggedIn":true}"#
        #expect(claude(missing) == AgentProfileStatus(state: .folderNotConfirmed))
    }

    @Test("Output that is not JSON, or an exit code other than 0 and 1, cannot be checked")
    func unusable() {
        #expect(claude("Not logged in.", exit: 1) == AgentProfileStatus(state: .couldNotCheck))
        #expect(claude("", exit: 0) == AgentProfileStatus(state: .couldNotCheck))
        #expect(claude("[1,2]") == AgentProfileStatus(state: .couldNotCheck))
        #expect(claude("{}") == AgentProfileStatus(state: .couldNotCheck))
        #expect(claude(signedIn(), exit: 2) == AgentProfileStatus(state: .couldNotCheck))
        #expect(claude(signedIn(), exit: -1) == AgentProfileStatus(state: .couldNotCheck))
    }

    @Test("An expiry in the past gives expired; one in the future does not")
    func expiry() {
        #expect(
            claude(signedIn(extra: #","loginExpiresAt":"2020-01-01T00:00:00Z""#))
                == AgentProfileStatus(state: .expired, kindWord: "Subscription"))
        #expect(
            claude(signedIn(extra: #","loginExpiresAt":"2020-01-01T00:00:00.123Z""#)).state
                == .expired)
        #expect(
            claude(signedIn(extra: #","loginExpiresAt":"2999-01-01T00:00:00Z""#)).state == .signedIn
        )
    }

    @Test("An expiry that does not parse is ignored")
    func expiryUnparsed() {
        #expect(claude(signedIn(extra: #","loginExpiresAt":"soon""#)).state == .signedIn)
        #expect(claude(signedIn(extra: #","loginExpiresAt":1000"#)).state == .signedIn)
        #expect(claude(signedIn(extra: #","loginExpiresAt":null"#)).state == .signedIn)
    }

    @Test("The email is kept only when asked, on one line, within 254 characters")
    func email() {
        #expect(claude(signedIn()).email == nil)
        #expect(claude(signedIn(), email: true).email == "a@example.com")
        let multiline = #"{"loggedIn":true,"email":"a@x.com\nb","configDirectory":"\#(folder)"}"#
        #expect(claude(multiline, email: true).email == nil)
        let long = String(repeating: "a", count: 255)
        let tooLong = #"{"loggedIn":true,"email":"\#(long)","configDirectory":"\#(folder)"}"#
        #expect(claude(tooLong, email: true).email == nil)
        let limit = String(repeating: "a", count: 254)
        let atLimit = #"{"loggedIn":true,"email":"\#(limit)","configDirectory":"\#(folder)"}"#
        #expect(claude(atLimit, email: true).email == limit)
    }

    @Test("A value of an odd type does not hide the other keys")
    func oddTypes() {
        let json = #"{"loggedIn":true,"email":5,"authMethod":["x"],"configDirectory":"\#(folder)"}"#
        #expect(claude(json, email: true) == AgentProfileStatus(state: .signedIn))
    }

    @Test("The value holds neither the organisation id nor a token")
    func noSecrets() {
        let json = signedIn(
            extra:
                #","accessToken":"sk-ant-oat01-SECRET","refreshToken":"RT-SECRET","apiKey":"sk-KEY""#
        )
        let status = claude(json, email: true)
        let text = String(describing: status) + String(reflecting: status)
        #expect(!text.contains("org-123"))
        #expect(!text.contains("Example"))
        #expect(!text.contains("SECRET"))
        #expect(!text.contains("sk-"))
        #expect(
            Mirror(reflecting: status).children.map { $0.label ?? "" }.sorted()
                == ["email", "kindWord", "state"])
    }

    @Test("The two checked Codex lines")
    func codexChecked() {
        #expect(
            AgentProfileStatus.codex(output: Data("Logged in using ChatGPT\n".utf8), exitCode: 0)
                == AgentProfileStatus(state: .signedIn, kindWord: "ChatGPT"))
        #expect(
            AgentProfileStatus.codex(output: Data("Not logged in\n".utf8), exitCode: 1)
                == AgentProfileStatus(state: .signedOut))
    }

    @Test("Other Codex output")
    func codexOther() {
        #expect(
            AgentProfileStatus.codex(output: Data("Logged in using an API key\n".utf8), exitCode: 0)
                == AgentProfileStatus(state: .signedIn))
        #expect(
            AgentProfileStatus.codex(
                output: Data("Logged in using ChatGPT (more)".utf8), exitCode: 0)
                == AgentProfileStatus(state: .signedIn))
        #expect(
            AgentProfileStatus.codex(output: Data(), exitCode: 0)
                == AgentProfileStatus(state: .signedIn))
        #expect(
            AgentProfileStatus.codex(output: Data("boom".utf8), exitCode: 1)
                == AgentProfileStatus(state: .couldNotCheck))
        #expect(
            AgentProfileStatus.codex(output: Data("Not logged in".utf8), exitCode: 2)
                == AgentProfileStatus(state: .couldNotCheck))
    }
}
