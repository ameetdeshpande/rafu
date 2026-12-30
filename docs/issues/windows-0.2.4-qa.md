# Rafu 0.2.4 for Windows · verification report

[GitHub prerelease](https://github.com/ameetdeshpande/rafu/releases/tag/windows-v0.2.4) · [Rafu.exe](https://github.com/ameetdeshpande/rafu/releases/download/windows-v0.2.4/Rafu.exe) · [Portable ZIP](https://github.com/ameetdeshpande/rafu/releases/download/windows-v0.2.4/Rafu-0.2.4-Windows-x64.zip) · [Checksums](https://github.com/ameetdeshpande/rafu/releases/download/windows-v0.2.4/SHA256SUMS.txt)

The [upload job](https://github.com/ameetdeshpande/rafu/actions/runs/52820826452) verified the original archive and executable before upload. The [published assets](windows-0.2.4-evidence/release.json) match both SHA-256 digests. The release tag points to the tested source. The first automated release creation attempts failed. A separate draft, upload and publication succeeded.

30 December 2026 UTC · [Source ca1fbeb7](https://github.com/ameetdeshpande/rafu/commit/ca1fbeb7176f563a59ef5b501d4f2d8faad7ae04) · [Windows build](https://github.com/ameetdeshpande/rafu/actions/runs/52819058274) · [Original ZIP](https://github.com/ameetdeshpande/rafu/actions/runs/52819058274/artifacts/18269643301)

**Rafu MCP has five messaging tools on Windows.** The [Mac comparison](windows-mcp-tools.md) lists all 28 Mac tools and their inputs. The 25 tools for board control, terminals, agents, diagrams, exports and meetings remain absent from Windows. The two servers also have different send and receive contracts.

| Portable x64 file | SHA-256 |
| --- | --- |
| Rafu.exe | `ebdcb53280a49fb4fe5c2685b2f13c90d099974238cbb7c995a811546ce9162c` |
| Rafu-0.2.4-Windows-x64.zip | `e8f4a90f543e5466d1a918c4db2d8a5d761b185ff2f1a35450a1dc092c72d8ae` |

This build is unsigned. Windows 11 on Arm runs it under x64 emulation. Close Rafu and back up `%LOCALAPPDATA%\Rafu` before testing. Check the ZIP with `Get-FileHash`. Extract it to a new folder and run `powershell.exe -NoProfile -File .\CheckPackage.ps1` there. Named edges use a new format. Restore the backup before opening an older build.

## Windows 11 guest retest on the release source

The VMPal tester installed artifact 18269643301 from ca1fbeb7. **All three terminals started. Only Claude connected to Rafu MCP.** The guest confirmed Grok 4.7 and GPT-6.2 Sol. Claude displayed an inbox ID. Both Grok sessions still showed Waiting for MCP after 40 seconds. Two temporary definitions existed. Both Grok `/mcp` views listed only hosted Cursor connectors. Neither listed `rafu`. There was no three-way provider exchange through Rafu.

Grok Build 2.0.31 rejects the explicit agent option in its background service. The process-local fallback prevents the launch failure but did not register this server in the tested unified service. The test does not establish which internal component ignored the definition. The documented configuration overlay cannot add MCP servers. No user configuration or approval policy was changed. Leave these links visual until both clients report an MCP ID.

At 47% Fit the triangle showed distinct named roles. The guest captured a frame with diagonal streaks and black cards immediately after Fit. The following capture was clear. The synchronization change did not eliminate the defect.

## Who sent the message?

![Three messages awaiting receipt on the board](windows-0.2.4-evidence/waiting.png)

These captures use a GNU Windows x64 build under Wine 10 and three controlled clients. Each client ran in its own Rafu terminal and launched the real executable as an MCP helper. The clients checked the per-process launch arguments and temporary Grok definition. No provider or account was involved.

1. The [saved lineup](windows-0.2.4-evidence/lineup.png) has a Claude Builder, a Grok Tester with the CLI default and a second Grok for Review and docs with `gpt-6.2-sol`. After an explicit fresh start, [all three clients discovered Rafu](windows-0.2.4-evidence/ready.png). The lineup and Cursor setup pictures are from an earlier development build.
2. At 1280 × 709 the [three idle links](windows-0.2.4-evidence/idle.png) show each pair by role. Under Allow, sends 4, 5 and 6 changed all three labels to Awaiting receipt. The dot marks the sender. The arrow points to the recipient. The long route clears the middle terminal. [All three clients acknowledged receipt](windows-0.2.4-evidence/receipt.png).
3. The Tester replied to message 4 with message 7. [The arrow reversed and stayed visible after delivery](windows-0.2.4-evidence/reply.png). The other two labels retained their direction. [Synthetic message records](windows-0.2.4-evidence/trio.txt)
4. Selecting a label opened [Edit link](windows-0.2.4-evidence/edit.png). Changing one route to [Visual only](windows-0.2.4-evidence/visual.png) removed its messaging state. After reopening, [the saved names and models remained](windows-0.2.4-evidence/row.png). No process or message permission was restored. A [triangular test layout](windows-0.2.4-evidence/triangle.png) has the same three names with one visual edge and two offline routes.

The same sequence ran again after changing the positions in the disposable board fixture and selecting **Fit all**. All four runs returned identical synthetic records, including the reply ID. The 192 DPI desktop used 2560 × 1418 physical pixels for 1280 × 709 logical points.

| Layout and DPI | Three simultaneous sends | Reply and receipts |
| --- | --- | --- |
| Row, 96 | [Waiting](windows-0.2.4-evidence/waiting.png) | [Reply](windows-0.2.4-evidence/reply.png) |
| Triangle, 96 | [Waiting](windows-0.2.4-evidence/pending-triangle.png) | [Reply](windows-0.2.4-evidence/reply-triangle.png) |
| Row, 192 | [Waiting](windows-0.2.4-evidence/hi-waiting-row.png) | [Reply](windows-0.2.4-evidence/hi-reply-row.png) |
| Triangle, 192 | [Waiting](windows-0.2.4-evidence/hi-waiting.png) | [Reply](windows-0.2.4-evidence/hi-reply.png) |

## Follow-up to the Windows 11 findings

The [previous guest report](windows-0.2.3-vm-regression.md) covers 0.2.3. The Windows 11 tester also ran [an earlier 0.2.4 build](https://github.com/ameetdeshpande/rafu/commit/d7b4f4fa495d1ce8edf4b40a09cb312d87cb2ab4). It had the same version string. Use BUILD.json to distinguish it from this package.

- **Connection names and message direction (WIN-23, WIN-25).** The guest tester confirmed three named visual links in a triangle. On a live Claude pair a request and reply left the same double arrow in that earlier build. The new display uses the newest outstanding message for each pair. With no outstanding item, it shows the most recent send. Pausing or switching off clears this display. Agent control still governs delivery.
- **Claude startup and wake (WIN-01, WIN-22, WIN-27).** Two signed-in Claude Code 2.1.356 sessions exchanged a real request and reply on 0.2.3 despite the startup warning. The new UI separates tool discovery from channel consent. Check `/mcp` and call `list_connections`. Review each development channel prompt. A wake can start a paid turn. The upstream warning may still appear.
- **Grok Build (WIN-03, WIN-24).** Both Grok roles started on the earlier guest build with MCP off. With MCP enabled, the unified service rejected `--agent` on startup. The [real Linux 2.0.31 CLI check](https://github.com/ameetdeshpande/rafu/actions/runs/52818579112) reproduced exit 1. The [revised launches](windows-0.2.4-evidence/grok-startup.txt) with and without a model stayed open until the test harness stopped them, as did the standard launch. The [option list](windows-0.2.4-evidence/grok-help.txt) alone could not reveal this failure.
- **Grok discovery.** Rafu sets [GROK_AGENT](https://github.com/xai-org/grok-build/blob/2bdd1d6a6369de0e8c68132ea4539e9abd9e14a8/crates/codegen/xai-grok-shell/src/agent/mvp_agent/agent_ops.rs#L3989-L4013) only for the new process. It removes the temporary definition when the endpoint closes. An explicit Grok agent setting can override it. [An isolated ACP check](https://github.com/ameetdeshpande/rafu/actions/runs/52815986675) required authentication. Check both signed-in terminals for separate MCP IDs and call `list_connections` before attempting a real handoff. Grok and Codex require manual inbox pickup. A running terminal, a shared file or a visual arrow proves no message delivery.
- **Rendering under load (WIN-26).** Rafu combines output repaint requests and synchronizes OpenGL on Windows Arm. An automated test feeds 5,000 lines through the parser in a three-pane layout at 192 DPI and checks the resulting draw geometry. It cannot detect display driver or VM compositor faults. Repeat the guest load and compare guest and host captures. The rendering issue remains open.
- **AI provider configuration (WIN-08).** Loopback tests check five request formats, exact preview bodies and headers, streaming, error redaction, redirects, invalid keys and settings reload. They use controlled responses and no live API keys. The selected Grok model is a launch request. Only the signed-in provider can confirm the model served.

## Cursor CLI

The [pinned Windows x64 distribution](https://github.com/ameetdeshpande/rafu/actions/runs/52814311446) passed direct version and help checks using its bundled Node executable. [Package details](windows-0.2.4-evidence/cursor-distribution.txt) · [Discovery with a fixture](windows-0.2.4-evidence/cursor.png)

**Open issue.** With the real CLI in [Rafu’s Windows pseudo console](https://github.com/ameetdeshpande/rafu/actions/runs/52817995694), version and help both exited 0, but both captured screens were empty. Closing the console and waiting for output did not clear this failure. The [separate process retest](https://github.com/ameetdeshpande/rafu/actions/runs/52819058322) also failed. [Runner notices](windows-0.2.4-evidence/cursor-conpty.txt). Test Version and CLI help on an interactive Windows desktop. No Cursor login, model response or MCP integration is claimed. Old Cursor roles must be selected again in Agents to enable the new launcher.

## Automated checks

- Windows Server 2022 x64 with MSVC passed 156 tests. The [runner](windows-0.2.4-evidence/native.json) checked imports, extracted files, PowerShell 5.1 and 7, then ran two isolated pairs and a three-role exchange through the downloaded EXE. [Native results](windows-0.2.4-evidence/native-results.txt) · [Artifact metadata](windows-0.2.4-evidence/artifact.json)
- Rust 1.94.0 passed 156 [Windows GNU tests under Wine](windows-0.2.4-evidence/wine.txt) and 152 [Linux tests](windows-0.2.4-evidence/linux.txt). Wine console warnings do not establish native Windows behavior. The GUI tests cover label selection at 100%, 150% and 200% scale. The captures above include 200% scaling.
