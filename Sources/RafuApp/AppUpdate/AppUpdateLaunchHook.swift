import Foundation

/// The one launch call for the updater and the "Move to Applications"
/// offer. The app delegate calls `start()` one time after launch.
enum AppUpdateLaunchHook {
    private static var movePrompt: MoveToApplicationsPrompt?

    @MainActor static func start() {
        AppUpdateStore.shared.start()
        guard movePrompt == nil else { return }
        let prompt = MoveToApplicationsPrompt()
        movePrompt = prompt
        prompt.startIfNeeded()
    }
}
