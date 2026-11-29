import Foundation
import RafuCore

/// The terminals of one account that want a share now. One read of the
/// account's files serves all of them.
nonisolated struct TerminalShareGroup: Equatable, Sendable {
    let kind: AgentProfileKind
    /// The account folder: a profile's folder, or the CLI's default folder.
    let root: URL
    /// The session id of each terminal.
    let sessions: [CanvasCardID: String]
    let now: Date
}

/// Reads the part of an account's 5-hour tokens that each terminal made,
/// from the transcripts (Claude Code) or rollouts (Codex) on this Mac.
///
/// Bounded like the usage reader (`LocalUsageFiles`): at most 30 files, the
/// last 256 KiB of each, and only files below `<account folder>/projects` or
/// `<account folder>/sessions` (a linked folder is refused). It holds no
/// text: the decoders keep a session id, a date and a token count. It runs
/// off the main actor and stops between files when the task is cancelled.
nonisolated enum TerminalShareReader {
    /// The window of the share: the 5-hour usage window.
    static let window: TimeInterval = 5 * 60 * 60

    /// The default account's folder of one agent.
    static func defaultRoot(
        for kind: AgentProfileKind,
        home: URL = FileManager.default.homeDirectoryForCurrentUser
    ) -> URL {
        home.appending(path: kind.defaultFolderName, directoryHint: .isDirectory)
    }

    /// The folder of a profile account. `nil` when the stored text is not an
    /// absolute path (the usage reader refuses it in the same way).
    static func root(forProfileFolder folder: String) -> URL? {
        guard folder.hasPrefix("/") else { return nil }
        return URL(fileURLWithPath: folder, isDirectory: true)
    }

    /// The share of each terminal in the group. A terminal with no tokens in
    /// the window, or an account with none, has no entry (no mark).
    @concurrent
    static func shares(for group: TerminalShareGroup) async -> [CanvasCardID:
        SessionTokenShare.Share]
    {
        let windowStart = group.now.addingTimeInterval(-window)
        let samples = samples(kind: group.kind, root: group.root, windowStart: windowStart)
        guard !samples.isEmpty, !Task.isCancelled else { return [:] }
        var result: [CanvasCardID: SessionTokenShare.Share] = [:]
        for (card, sessionID) in group.sessions {
            if let share = SessionTokenShare.share(
                sessionID: sessionID.lowercased(), samples: samples, windowStart: windowStart,
                now: group.now)
            {
                result[card] = share
            }
        }
        return result
    }

    /// One sample for each answer line in the newest files of the account.
    /// Session ids are lower case.
    static func samples(kind: AgentProfileKind, root: URL, windowStart: Date)
        -> [SessionTokenShare.Sample]
    {
        let folder = kind == .claude ? "projects" : "sessions"
        guard let directory = UsageAccountReader.childFolder(root, folder) else { return [] }
        let files = LocalUsageFiles.filesSortedByModificationDate(
            under: directory, matching: { isTranscript($0, kind: kind) },
            modifiedOnOrAfter: windowStart
        ).prefix(LocalUsageFiles.maxClaudeTranscriptFiles)
        var samples: [SessionTokenShare.Sample] = []
        for url in files {
            if Task.isCancelled { break }
            let sessionID = sessionID(ofFileNamed: url.lastPathComponent)
            for line in LocalUsageFiles.tailLines(
                of: url, maxBytes: LocalUsageFiles.maxBytesPerClaudeFile)
            {
                let data = Data(line.utf8)
                let sample =
                    kind == .claude
                    ? SessionTokenShare.claudeSample(line: data, sessionID: sessionID)
                    : SessionTokenShare.codexSample(line: data, sessionID: sessionID)
                if let sample { samples.append(sample) }
            }
        }
        return samples
    }

    private static func isTranscript(_ url: URL, kind: AgentProfileKind) -> Bool {
        guard url.pathExtension == "jsonl" else { return false }
        return kind == .claude || url.lastPathComponent.hasPrefix("rollout-")
    }

    /// The session id in a transcript or rollout file name, in lower case:
    /// the whole name without `.jsonl` for Claude Code, and the id at the end
    /// of `rollout-<date>-<id>.jsonl` for Codex (a UUID, 36 characters).
    static func sessionID(ofFileNamed name: String) -> String {
        let stem = name.hasSuffix(".jsonl") ? String(name.dropLast(".jsonl".count)) : name
        if stem.hasPrefix("rollout-"), stem.count >= 36 {
            let tail = String(stem.suffix(36))
            if UUID(uuidString: tail) != nil { return tail.lowercased() }
        }
        return stem.lowercased()
    }
}
