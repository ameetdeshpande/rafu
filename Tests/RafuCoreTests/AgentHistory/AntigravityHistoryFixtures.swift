import Foundation
import SQLite3

@testable import RafuCore

// Synthetic Antigravity fixtures. Every value is invented; the shapes follow
// the index table and transcript keys seen with `agy` 1.5.20 (key and column
// names only). No test reads ~/.gemini and no test starts `agy`.

enum AntigravityFixtures {
    static let topID = "aaaaaaaa-1111-4111-8111-111111111111"
    static let secondID = "aaaaaaaa-2222-4222-8222-222222222222"
    static let childID = "aaaaaaaa-3333-4333-8333-333333333333"
    static let nestedID = "aaaaaaaa-4444-4444-8444-444444444444"
    static let emptyID = "aaaaaaaa-5555-4555-8555-555555555555"
    static let otherAppID = "aaaaaaaa-6666-4666-8666-666666666666"
    static let noTranscriptID = "aaaaaaaa-7777-4777-8777-777777777777"

    /// The vendor table, with the columns Rafu reads and a few it does not.
    /// Write-ahead-log mode, as `agy` uses: a plain read-only open of such a
    /// file can create `-shm`; the immutable open must not.
    static let schema = """
        PRAGMA journal_mode = WAL;
        CREATE TABLE `conversation_summaries` (`conversation_id` text,`title` text NOT NULL DEFAULT "",\
        `preview` text NOT NULL DEFAULT "",`step_count` integer NOT NULL DEFAULT 0,\
        `last_modified_time` datetime NOT NULL,`workspace_uris` text NOT NULL,\
        `status` text NOT NULL DEFAULT "",`parent_conversation_id` text NOT NULL DEFAULT "",\
        `nesting_depth` integer NOT NULL DEFAULT 0,`killed` numeric NOT NULL DEFAULT false,\
        `last_user_input_time` datetime NOT NULL,`app_data_dir` text NOT NULL DEFAULT "",\
        `raw_summary` blob,PRIMARY KEY (`conversation_id`));
        PRAGMA user_version = 3;
        """

    struct Row {
        var id: String
        var title = ""
        var preview = ""
        var steps = 3
        var modified = "2026-11-29 09:07:13.892428+00:00"
        var uris = #"["file:///work/alpha"]"#
        var parent = ""
        var depth = 0
        var appDataDir = "antigravity-cli"
    }

    /// A folder laid out like `~/.gemini/antigravity-cli`.
    struct Home {
        let directory: URL

        var database: URL { directory.appendingPathComponent("conversation_summaries.db") }
        var brain: URL { directory.appendingPathComponent("brain", isDirectory: true) }

        func transcript(_ id: String) -> URL {
            AntigravityHistoryParser.transcriptURL(brainDirectory: brain, conversationID: id)
        }

        func remove() {
            try? FileManager.default.removeItem(at: directory.deletingLastPathComponent())
        }
    }

    static func makeHome(
        rows: [Row], transcripts: [String: String], folderName: String = "antigravity-cli"
    ) throws -> Home {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("rafu-agy-\(UUID().uuidString)", isDirectory: true)
        let home = Home(directory: root.appendingPathComponent(folderName, isDirectory: true))
        try FileManager.default.createDirectory(
            at: home.directory, withIntermediateDirectories: true)
        try createDatabase(at: home.database, rows: rows)
        // Apple's SQLite keeps `-wal` and `-shm` after the last close. Remove
        // them, so the test can see whether the reader makes new ones.
        for suffix in ["-wal", "-shm"] {
            try? FileManager.default.removeItem(atPath: home.database.path + suffix)
        }
        for (id, text) in transcripts {
            try AgentHistoryFixtures.write(text, to: home.transcript(id))
        }
        return home
    }

    /// The standard set: two listed rows and five that must stay hidden.
    static func standardHome(folderName: String = "antigravity-cli") throws -> Home {
        let rows = [
            Row(
                id: topID, title: "Fix the\nparser", preview: "ignored",
                modified: "2026-11-29 09:07:13.892428+00:00"),
            Row(
                id: secondID, title: "", preview: "Write the docs", steps: 7,
                modified: "2026-11-28 08:00:00+00:00",
                uris: #"["file:///work/my%20app","file:///work/other"]"#),
            Row(id: childID, title: "Child", parent: topID, depth: 1),
            Row(id: nestedID, title: "Nested", depth: 1),
            Row(id: emptyID, title: "Usage probe", steps: 0),
            Row(id: otherAppID, title: "Desktop app", appDataDir: "antigravity"),
            Row(id: noTranscriptID, title: "No transcript"),
        ]
        var transcripts: [String: String] = [:]
        for id in [topID, secondID, childID, nestedID, emptyID, otherAppID] {
            transcripts[id] = transcript
        }
        return try makeHome(rows: rows, transcripts: transcripts, folderName: folderName)
    }

    static func createDatabase(at url: URL, rows: [Row]) throws {
        var database: OpaquePointer?
        guard sqlite3_open(url.path, &database) == SQLITE_OK, let database else {
            throw FixtureError.sqlite
        }
        defer { sqlite3_close(database) }
        guard sqlite3_exec(database, schema, nil, nil, nil) == SQLITE_OK else {
            throw FixtureError.sqlite
        }
        let insert = """
            INSERT INTO conversation_summaries (conversation_id, title, preview, step_count, \
            last_modified_time, workspace_uris, parent_conversation_id, nesting_depth, \
            last_user_input_time, app_data_dir) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """
        let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        for row in rows {
            var statement: OpaquePointer?
            guard sqlite3_prepare_v2(database, insert, -1, &statement, nil) == SQLITE_OK,
                let statement
            else { throw FixtureError.sqlite }
            defer { sqlite3_finalize(statement) }
            let texts: [(Int32, String)] = [
                (1, row.id), (2, row.title), (3, row.preview), (5, row.modified), (6, row.uris),
                (7, row.parent), (9, row.modified), (10, row.appDataDir),
            ]
            for (index, value) in texts {
                sqlite3_bind_text(statement, index, value, -1, transient)
            }
            sqlite3_bind_int64(statement, 4, Int64(row.steps))
            sqlite3_bind_int64(statement, 8, Int64(row.depth))
            guard sqlite3_step(statement) == SQLITE_DONE else { throw FixtureError.sqlite }
        }
    }

    /// A valid SQLite database with another table only.
    static func createOtherDatabase(at url: URL) throws {
        var database: OpaquePointer?
        guard sqlite3_open(url.path, &database) == SQLITE_OK, let database else {
            throw FixtureError.sqlite
        }
        defer { sqlite3_close(database) }
        guard sqlite3_exec(database, "CREATE TABLE other (x text);", nil, nil, nil) == SQLITE_OK
        else { throw FixtureError.sqlite }
    }

    enum FixtureError: Error {
        case sqlite
    }

    static func line(_ object: [String: Any]) -> String {
        let data = try! JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
        return String(decoding: data, as: UTF8.self)
    }

    /// Every step type seen, an unknown type, and a bad line.
    static let transcript =
        [
            line([
                "type": "USER_INPUT", "source": "USER_EXPLICIT", "status": "DONE",
                "step_index": 0, "created_at": "2026-11-29T09:00:00Z",
                "content":
                    "<USER_REQUEST>\nPlease read @Sources/App.swift and fix it\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nThe current local time is invented.\n</ADDITIONAL_METADATA>\n<USER_SETTINGS_CHANGE>\nmode\n</USER_SETTINGS_CHANGE>",
            ]),
            line([
                "type": "SYSTEM_MESSAGE", "source": "SYSTEM", "status": "DONE",
                "step_index": 1, "created_at": "2026-11-29T09:00:01Z",
                "content": "<SYSTEM_MESSAGE>invented</SYSTEM_MESSAGE>",
            ]),
            line([
                "type": "PLANNER_RESPONSE", "source": "MODEL", "status": "DONE",
                "step_index": 2, "created_at": "2026-11-29T09:00:02Z",
                "thinking": "Look at the file first.", "model": "example-model",
                "input_tokens": 10, "output_tokens": 5, "cache_read_tokens": 0,
                "tool_calls": [
                    [
                        "name": "read_file",
                        "args": ["Path": "/work/alpha/Sources/App.swift"],
                    ],
                    [
                        "name": "run_command",
                        "args": #"{"CommandLine":"swift build","WaitMsBeforeAsync":0}"#,
                    ],
                ],
            ]),
            line([
                "type": "GENERIC", "source": "MODEL", "status": "DONE", "step_index": 3,
                "created_at": "2026-11-29T09:00:03Z", "content": "\nstruct App {}\n",
            ]),
            line([
                "type": "GENERIC", "source": "MODEL", "status": "ERROR", "step_index": 4,
                "created_at": "2026-11-29T09:00:04Z", "content": "",
                "error": "build failed",
            ]),
            "not json at all",
            line([
                "type": "FUTURE_STEP_TYPE", "source": "MODEL", "status": "DONE",
                "step_index": 5, "content": "unknown",
            ]),
            line([
                "type": "PLANNER_RESPONSE", "source": "MODEL", "status": "DONE",
                "step_index": 6, "created_at": "2026-11-29T09:00:06.5Z",
                "content": "The build passes now.",
            ]),
        ].joined(separator: "\n") + "\n"
}
