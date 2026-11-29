import Testing

@testable import RafuApp

struct TerminalChildEnvironmentTests {
    @Test func removesClaudeCodeHostSessionKeysButKeepsUserConfiguration() {
        let base: [String: String] = [
            "CLAUDECODE": "1",
            "CLAUDE_PID": "4242",
            "CLAUDE_EFFORT": "40",
            "CLAUDE_CODE_SESSION_ID": "fixture-session",
            "CLAUDE_CODE_CHILD_SESSION": "1",
            "CLAUDE_CODE_ENTRYPOINT": "fixture-entry",
            "CLAUDE_CODE_EXECPATH": "/fixture/claude",
            "CLAUDE_CODE_MESSAGING_SOCKET": "/fixture/socket",
            "CLAUDE_CODE_MESSAGING_TOKEN": "fixture-messaging-token",
            "CLAUDE_CODE_BRIDGE_SESSION_ID": "fixture-bridge",
            "CLAUDE_CODE_SESSION_ATTENDED": "1",
            "ANTHROPIC_API_KEY": "fixture-anthropic-key",
            "ANTHROPIC_BASE_URL": "https://fixture.example",
            "CLAUDE_CONFIG_DIR": "/fixture/claude-config",
            "CLAUDE_CODE_USE_BEDROCK": "1",
            "HOME": "/fixture/home",
            "PATH": "/usr/bin:/bin",
        ]
        let scrubbed = TerminalChildEnvironment.scrubbed(base)
        for key in [
            "CLAUDECODE", "CLAUDE_PID", "CLAUDE_EFFORT", "CLAUDE_CODE_SESSION_ID",
            "CLAUDE_CODE_CHILD_SESSION", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_EXECPATH",
            "CLAUDE_CODE_MESSAGING_SOCKET", "CLAUDE_CODE_MESSAGING_TOKEN",
            "CLAUDE_CODE_BRIDGE_SESSION_ID", "CLAUDE_CODE_SESSION_ATTENDED",
        ] {
            #expect(scrubbed[key] == nil, "\(key) should have been removed")
        }
        for key in [
            "ANTHROPIC_API_KEY", "ANTHROPIC_BASE_URL", "CLAUDE_CONFIG_DIR",
            "CLAUDE_CODE_USE_BEDROCK",
            "HOME", "PATH",
        ] {
            #expect(scrubbed[key] == base[key], "\(key) should have been kept")
        }
    }

    @Test func leavesAnEnvironmentWithoutClaudeCodeKeysUnchanged() {
        let base: [String: String] = ["HOME": "/fixture/home", "PATH": "/usr/bin:/bin"]
        #expect(TerminalChildEnvironment.scrubbed(base) == base)
    }

    @Test func scrubRemovesInheritedRafuWrapperFoldersFromPath() {
        let first = "/var/folders/ab/T/rafu-canvas-shell-AAAA"
        let second = "/private/var/folders/ab/T/rafu-canvas-shell-BBBB/"
        let base = ["PATH": "\(first):/opt/bin::\(second):/usr/bin:/bin:/opt/rafu-canvas-shell"]
        // Order is kept, an empty entry is kept, and only wrapper folders go.
        #expect(
            TerminalChildEnvironment.scrubbed(base)["PATH"]
                == "/opt/bin::/usr/bin:/bin:/opt/rafu-canvas-shell")
        let clean = ["PATH": "/usr/bin:/bin"]
        #expect(TerminalChildEnvironment.scrubbed(clean) == clean)
    }

    @Test func scrubRemovesInheritedEnsembleKeys() {
        let base: [String: String] = [
            "RAFU_CANVAS_TOKEN": "fixture-token", "RAFU_CANVAS_SOCKET": "/fixture/socket",
            "RAFU_CANVAS_BRIDGE_CLI": "/fixture/rafu",
            "RAFU_CANVAS_WRAPPER_DIR": "/fixture/rafu-canvas-shell-AAAA",
            "RAFU_CANVAS_LAUNCH_PID": "4242", "MCP_PROTOCOL_NEGOTIATION": "legacy",
            "CLAUDE_CODE_USE_BEDROCK": "1", "HOME": "/fixture/home",
        ]
        #expect(
            TerminalChildEnvironment.scrubbed(base)
                == ["CLAUDE_CODE_USE_BEDROCK": "1", "HOME": "/fixture/home"])
    }

    // Regression: Rafu Lightning started by a script from a release Rafu
    // terminal inherited that terminal's launcher folder in PATH and its
    // RAFU_CANVAS_* keys, so `claude` resolved to the other app's script.

    private static let inherited: [String: String] = [
        "RAFU_CANVAS_TOKEN": "fixture-token", "RAFU_CANVAS_SOCKET": "/fixture/socket",
        "RAFU_CANVAS_BRIDGE_CLI": "/Applications/Rafu.app/Contents/SharedSupport/bin/rafu",
        "RAFU_CANVAS_WRAPPER_DIR": "/var/folders/xx/T/rafu-canvas-shell-AAAA",
        "RAFU_CANVAS_LAUNCH_PID": "4242",
        "PATH": "/var/folders/xx/T/rafu-canvas-shell-AAAA:/Users/t/.local/bin:/usr/bin",
        "HOME": "/fixture/home",
    ]

    @Test func ownEnvironmentChangesNameEveryInheritedKeyAndTheCleanPath() {
        let changes = TerminalChildEnvironment.ownEnvironmentChanges(Self.inherited)
        #expect(
            changes.removedKeys == [
                "RAFU_CANVAS_BRIDGE_CLI", "RAFU_CANVAS_LAUNCH_PID", "RAFU_CANVAS_SOCKET",
                "RAFU_CANVAS_TOKEN", "RAFU_CANVAS_WRAPPER_DIR",
            ])
        #expect(changes.path == "/Users/t/.local/bin:/usr/bin")
    }

    @Test func ownEnvironmentChangesLeaveACleanEnvironmentAlone() {
        let changes = TerminalChildEnvironment.ownEnvironmentChanges([
            "PATH": "/usr/bin:/bin", "HOME": "/fixture/home", "RAFU_TEST": "1",
        ])
        #expect(changes.isEmpty)
    }

    @Test func sanitizeUnsetsAndSetsThroughTheSeamsOnly() {
        var unset: [String] = []
        var set: [(String, String)] = []
        let changes = TerminalChildEnvironment.sanitizeOwnEnvironment(
            environment: Self.inherited, unset: { unset.append($0) },
            set: { set.append(($0, $1)) })
        #expect(unset == changes.removedKeys)
        #expect(set.count == 1)
        #expect(set.first?.0 == "PATH")
        #expect(set.first?.1 == "/Users/t/.local/bin:/usr/bin")
    }
}
