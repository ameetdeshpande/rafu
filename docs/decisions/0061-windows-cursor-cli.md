# Offer Cursor CLI and Grok Build together on Windows

Accepted on 30 December 2026. This supersedes the Windows roster selection in [the Grok sign-in decision](0060-windows-grok-sign-in.md). The sign-in rules for Grok stay in effect.

The user requested Cursor CLI in addition to Grok. The [verified Windows distribution](https://github.com/ameetdeshpande/rafu/actions/runs/52814311446) provides a private Node runtime and entry point. Looking for the editor or a standalone agent executable misses this installation. Launch the runtime with the matching entry as a separate argument. Treat the paired launch scripts as installation markers. Never interpret a wrapper or change the PowerShell policy. Use explicit selection for ambiguous installs.

Keep the legacy Cursor identity inert. Let the user opt into the new CLI from Agents or a saved lineup. Launch only in visible terminals. Do not attach Rafu's MCP server or give the agent provider credentials. Revisit discovery if the package changes. See the [resolver](../../windows/src/agents/cursor.rs) and [test instructions](../../windows/AGENTS-TESTS.md).
