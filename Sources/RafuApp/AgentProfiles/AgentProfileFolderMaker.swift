import Foundation
import RafuCore

/// Makes the one empty folder of a new profile, and moves a folder that Rafu
/// made to the Trash when the user asks. It writes nothing into a folder and
/// never changes a folder that is already there.
nonisolated struct AgentProfileFolderMaker: Sendable {
    enum Failure: Error, Equatable {
        case parentMissing
        case alreadyExists
        case couldNotMake
        case notMadeByRafu
        case couldNotTrash
    }

    /// Moves one item to the Trash. Tests give a fake, so no test item goes to
    /// the user's real Trash.
    let trashItem: @Sendable (URL) throws -> Void

    init(
        trashItem: @escaping @Sendable (URL) throws -> Void = { url in
            try FileManager.default.trashItem(at: url, resultingItemURL: nil)
        }
    ) {
        self.trashItem = trashItem
    }

    /// Makes `path` as an empty folder with mode 0700. The parent must exist;
    /// no parent is made. An existing item at `path` is not touched.
    @concurrent
    func make(at path: String) async throws(Failure) {
        let fileManager = FileManager.default
        let parent = (path as NSString).deletingLastPathComponent
        var isFolder: ObjCBool = false
        guard fileManager.fileExists(atPath: parent, isDirectory: &isFolder), isFolder.boolValue
        else { throw .parentMissing }
        // `fileExists` follows a link; a dangling link is still "there".
        guard !fileManager.fileExists(atPath: path),
            (try? fileManager.destinationOfSymbolicLink(atPath: path)) == nil
        else { throw .alreadyExists }
        do {
            try fileManager.createDirectory(
                atPath: path, withIntermediateDirectories: false,
                attributes: [.posixPermissions: 0o700])
            // The process umask can only remove bits; set the mode again so
            // the result is exactly 0700.
            try fileManager.setAttributes([.posixPermissions: 0o700], ofItemAtPath: path)
        } catch {
            throw .couldNotMake
        }
    }

    /// Removes a folder that `make` made a moment ago, when it is still
    /// empty. Used only when the profile could not be saved after the make.
    @concurrent
    func undoMake(at path: String) async {
        let fileManager = FileManager.default
        guard let contents = try? fileManager.contentsOfDirectory(atPath: path), contents.isEmpty
        else { return }
        try? fileManager.removeItem(atPath: path)
    }

    /// Moves the profile folder to the Trash, only when Rafu made it.
    @concurrent
    func trash(_ profile: AgentProfile) async throws(Failure) {
        guard profile.createdByRafu else { throw .notMadeByRafu }
        do {
            try trashItem(URL(fileURLWithPath: profile.configDirectory, isDirectory: true))
        } catch {
            throw .couldNotTrash
        }
    }
}

/// The file reads of the Agent profiles section, behind one seam so a test
/// can count them. Each call runs off the main actor.
nonisolated protocol AgentProfileFileAccess: Sendable {
    /// The names in a folder, or `nil` when it cannot be listed. Opens no
    /// file.
    func entryNames(inFolder path: String) -> [String]?
    func isDirectory(_ path: String) -> Bool
    /// A regular file, not a link and not a folder.
    func isRegularFile(_ path: String) -> Bool
    /// At most `maxBytes` from the start of the file.
    func readPrefix(_ path: String, maxBytes: Int) -> Data?
}

nonisolated struct AgentProfileLocalFileAccess: AgentProfileFileAccess {
    func entryNames(inFolder path: String) -> [String]? {
        try? FileManager.default.contentsOfDirectory(atPath: path)
    }

    func isDirectory(_ path: String) -> Bool {
        AgentProfileStore.folderExists(path)
    }

    func isRegularFile(_ path: String) -> Bool {
        // `attributesOfItem` does not follow a link.
        let type =
            (try? FileManager.default.attributesOfItem(atPath: path))?[.type]
            as? FileAttributeType
        return type == .typeRegular
    }

    func readPrefix(_ path: String, maxBytes: Int) -> Data? {
        guard let handle = FileHandle(forReadingAtPath: path) else { return nil }
        defer { try? handle.close() }
        return try? handle.read(upToCount: maxBytes)
    }
}
