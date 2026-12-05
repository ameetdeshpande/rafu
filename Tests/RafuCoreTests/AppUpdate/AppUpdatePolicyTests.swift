import Testing

@testable import RafuCore

struct AppUpdatePolicyTests {
    private let feed = "https://github.com/vatsalsaglani/rafu/releases/download/updates/appcast.xml"
    private let key = "test-public-key"

    @Test func aConfiguredReleaseBuildMayUpdate() {
        #expect(
            AppUpdatePolicy.availability(
                isLightning: false, version: "0.1.31", feedURL: feed, publicKey: key) == .available)
        #expect(
            AppUpdatePolicy.availability(
                isLightning: false, version: "0.1.31-beta", feedURL: feed, publicKey: key)
                == .available)
    }

    @Test func rafuLightningNeverUpdatesEvenWhenConfigured() {
        #expect(
            AppUpdatePolicy.availability(
                isLightning: true, version: "0.1.31", feedURL: feed, publicKey: key) == .lightning)
    }

    @Test func aDevelopmentVersionNeverUpdates() {
        #expect(
            AppUpdatePolicy.availability(
                isLightning: false, version: "0.1.0-dev", feedURL: feed, publicKey: key)
                == .developmentBuild)
    }

    @Test(arguments: [
        (String?.none, String?.some("k")), (.some("https://x/appcast.xml"), .none),
        (.some("  "), .some("k")), (.some("https://x/appcast.xml"), .some(" \n")),
        (.some("http://x/appcast.xml"), .some("k")),
    ])
    func aMissingFeedOrKeyIsNotConfigured(feedURL: String?, publicKey: String?) {
        #expect(
            AppUpdatePolicy.availability(
                isLightning: false, version: "0.1.31", feedURL: feedURL, publicKey: publicKey)
                == .notConfigured)
    }

    @Test func aBetaBuildReadsTheBetaChannelAndAReleaseBuildNone() {
        #expect(AppUpdatePolicy.allowedChannels(for: "0.1.30-beta") == ["beta"])
        #expect(AppUpdatePolicy.allowedChannels(for: "0.1.30-rc.1") == ["beta"])
        #expect(AppUpdatePolicy.allowedChannels(for: "0.1.30").isEmpty)
        #expect(AppUpdatePolicy.allowedChannels(for: "not a version").isEmpty)
    }
}
