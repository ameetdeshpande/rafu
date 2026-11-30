import CryptoKit
import Darwin
import Foundation

/// The one-shot marker that tells Antigravity (`agy`) at the end of a turn
/// that Ensemble messages wait for it.
///
/// `agy` has no channel push. Rafu's bridge writes one empty marker file
/// when a message waits in the inbox of an `agy` terminal on a live link;
/// the `Stop` hook helper (`rafu-agent-events agy <spool> --message-note`)
/// deletes it and, only when the delete succeeded, prints
/// `{"decision":"continue","reason":"<fixed note>"}`. `agy` then continues
/// the turn and reads the note (hand checks, `agy` 1.5.20).
///
/// The delete is the loop guard: `agy`'s own `continuationActive` stays
/// `false` in every loop, so it cannot stop a forced loop. One marker gives
/// at most one continue; only a new message writes a new marker.
///
/// - The folder is `AgentTrackingPaths.antigravityMessageNotes` (0700).
/// - The file name is the SHA-256 hex of the terminal's
///   `RAFU_CANVAS_TOKEN`. The token itself is never written.
/// - The file is empty (0600). No message text is ever written, and the
///   note is a fixed text.
///
/// Each call is one bounded system call (or a few), with no wait. The bridge
/// calls it off the main actor.
public nonisolated struct AntigravityMessageNote: Equatable, Sendable {
    /// The marker folder.
    public let directory: URL

    public init(directory: URL) {
        self.directory = directory
    }

    /// The marker folder that belongs to `spool`.
    public init(spool: URL) {
        directory = AgentTrackingPaths.antigravityMessageNotesDirectory(forSpool: spool)
    }

    // MARK: - Fixed texts

    /// The `Stop` reason the note follows: a normal turn end. Every other
    /// reason (an error, a limit, a cancel) gets `{}`.
    public static let turnEndReason = "NO_TOOL_CALL"

    /// The reason text of the continue output. Fixed: no peer text, no
    /// path, no token.
    public static func noteText(entryName: String) -> String {
        "Rafu Ensemble messages wait for you. Call the receive_messages tool of the \(entryName) server now, one message for each call until none waits, and do what the messages ask."
    }

    /// The one line Rafu types at an idle `agy` prompt (the opt-in
    /// automatic line, or the "Deliver" button). One line, no control
    /// characters, no peer text.
    public static func typedLine(entryName: String) -> String {
        "Rafu: Ensemble messages wait. Call the receive_messages tool of the \(entryName) server, one message for each call until none waits."
    }

    /// `{}` and a newline: the neutral output of an `agy` hook.
    public static let emptyOutput = AgentHookHelperPolicy.antigravityActivityOutput

    /// `{"decision":"continue","reason":"<note>"}` and a newline.
    public static func continueOutput(entryName: String) -> Data {
        let object: [String: String] = [
            "decision": "continue", "reason": noteText(entryName: entryName),
        ]
        guard
            let data = try? JSONSerialization.data(
                withJSONObject: object, options: [.sortedKeys, .withoutEscapingSlashes])
        else { return emptyOutput }
        return data + Data("\n".utf8)
    }

    // MARK: - Marker files

    /// The SHA-256 hex of `token`: the marker's file name.
    public static func markerName(token: String) -> String {
        SHA256.hash(data: Data(token.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    public func markerURL(token: String) -> URL {
        directory.appending(path: Self.markerName(token: token), directoryHint: .notDirectory)
    }

    /// Writes the marker for `token`. Creates the folder (0700) when it is
    /// missing; refuses a folder that is a symbolic link. An existing marker
    /// stays. Returns `false` when nothing could be written.
    @discardableResult
    public func arm(token: String) -> Bool {
        guard !token.isEmpty, prepareDirectory() else { return false }
        let descriptor = open(
            markerURL(token: token).path, O_WRONLY | O_CREAT | O_NOFOLLOW | O_CLOEXEC, 0o600)
        guard descriptor >= 0 else { return false }
        close(descriptor)
        return true
    }

    /// Deletes the marker for `token`. `true` only when this call deleted
    /// it: of two hook runs, only one can win. This is the loop guard.
    public func consume(token: String) -> Bool {
        guard !token.isEmpty, !AgentTrackingFileCheck.isSymbolicLink(directory) else {
            return false
        }
        return unlink(markerURL(token: token).path) == 0
    }

    /// Deletes the marker for `token`, if there is one.
    public func clear(token: String) {
        guard !token.isEmpty else { return }
        _ = consume(token: token)
    }

    /// Deletes every marker: a marker left by a Rafu that quit or crashed
    /// belongs to a terminal that is gone. Bounded to `maximumMarkers`
    /// files.
    public func clearAll() {
        guard !AgentTrackingFileCheck.isSymbolicLink(directory),
            let names = try? FileManager.default.contentsOfDirectory(atPath: directory.path)
        else { return }
        for name in names.prefix(Self.maximumMarkers) where Self.isMarkerName(name) {
            unlink(directory.appending(path: name).path)
        }
    }

    /// At most this many markers are removed by one `clearAll`.
    static let maximumMarkers = 4_096

    /// 64 lowercase hex characters.
    static func isMarkerName(_ name: String) -> Bool {
        name.utf8.count == 64
            && name.utf8.allSatisfy { (0x30...0x39).contains($0) || (0x61...0x66).contains($0) }
    }

    private func prepareDirectory() -> Bool {
        let fileManager = FileManager.default
        if AgentTrackingFileCheck.isSymbolicLink(directory) { return false }
        do {
            try fileManager.createDirectory(
                at: directory, withIntermediateDirectories: true,
                attributes: [.posixPermissions: 0o700])
            try fileManager.setAttributes(
                [.posixPermissions: 0o700], ofItemAtPath: directory.path)
        } catch {
            return false
        }
        return true
    }

    // MARK: - The `Stop` hook

    /// What the `Stop` hook helper prints for one `payload`. It deletes the
    /// marker only when every rule of
    /// `AgentHookAntigravityInput.messageNoteToken` holds, and prints the
    /// continue output only when that delete succeeded; else `{}`.
    public func stopOutput(payload: Data?, environment: [String: String], entryName: String)
        -> Data
    {
        guard let payload,
            let token = AgentHookAntigravityInput.messageNoteToken(
                payload: payload, environment: environment),
            consume(token: token)
        else { return Self.emptyOutput }
        return Self.continueOutput(entryName: entryName)
    }
}
