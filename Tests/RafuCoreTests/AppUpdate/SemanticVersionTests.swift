import Testing

@testable import RafuCore

struct SemanticVersionTests {
    private func version(_ text: String) throws -> SemanticVersion {
        try #require(SemanticVersion(text))
    }

    @Test func parsesTheCoreThePrereleaseAndATagPrefix() throws {
        let beta = try version("v0.1.30-beta.2+build.7")
        #expect(beta.major == 0 && beta.minor == 1 && beta.patch == 30)
        #expect(beta.prerelease == [.alphanumeric("beta"), .numeric(2)])
        #expect(beta.isPrerelease)
        #expect(beta.description == "0.1.30-beta.2")
        #expect(try !version("1.2.3").isPrerelease)
    }

    @Test(arguments: [
        "", "1", "1.2", "1.2.3.4", "01.2.3", "1.2.03", "1.2.3-", "1.2.3-01", "1.2.3-beta..1",
        "1.2.3+", "1.2.3-beta_1", "a.b.c", "-1.2.3", "1.2.3 ",
    ])
    func rejectsInvalidVersions(_ text: String) {
        #expect(SemanticVersion(text) == nil)
    }

    @Test func followsTheSemanticVersioningPrecedenceExample() throws {
        // The ordered list from the Semantic Versioning 2.0 specification.
        let ordered = try [
            "1.0.0-alpha", "1.0.0-alpha.1", "1.0.0-alpha.beta", "1.0.0-beta", "1.0.0-beta.2",
            "1.0.0-beta.11", "1.0.0-rc.1", "1.0.0",
        ].map(version)
        for (lower, higher) in zip(ordered, ordered.dropFirst()) {
            #expect(lower < higher, "\(lower) < \(higher)")
            #expect(!(higher < lower))
        }
    }

    @Test func aBetaIsBelowItsReleaseAndAboveTheLastRelease() throws {
        #expect(try version("0.1.29") < version("0.1.30-beta"))
        #expect(try version("0.1.30-beta") < version("0.1.30"))
        #expect(try version("0.1.30") < version("0.1.31-beta"))
        #expect(try version("0.1.9") < version("0.1.10"))
        #expect(try version("0.9.0") < version("1.0.0-alpha"))
    }

    @Test func buildMetadataDoesNotChangePrecedence() throws {
        #expect(try version("1.0.0+a") == version("1.0.0+b"))
        #expect(try !(version("1.0.0+a") < version("1.0.0")))
    }
}
