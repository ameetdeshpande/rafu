# Rafu 0.2.3 for Windows · verification report

[GitHub prerelease](https://github.com/ameetdeshpande/rafu/releases/tag/windows-v0.2.3) · [Rafu.exe](https://github.com/ameetdeshpande/rafu/releases/download/windows-v0.2.3/Rafu.exe) · [Portable ZIP](https://github.com/ameetdeshpande/rafu/releases/download/windows-v0.2.3/Rafu-0.2.3-Windows-x64.zip) · [Checksums](https://github.com/ameetdeshpande/rafu/releases/download/windows-v0.2.3/SHA256SUMS.txt)

The [publication job](https://github.com/ameetdeshpande/rafu/actions/runs/52813787488) checked the source and both files before upload. The [published assets](windows-0.2.3-evidence/release.json) match both build digests. The release tag points to the tested source.

30 December 2026 · [Source e3b72614](https://github.com/ameetdeshpande/rafu/commit/e3b72614d6a06a0fe3fbbd3c5141118abbc0aa9b) · [Windows build](https://github.com/ameetdeshpande/rafu/actions/runs/52812509824) · [Original ZIP](https://github.com/ameetdeshpande/rafu/actions/runs/52812509824/artifacts/18266613931)

This is an unsigned portable x64 test build. The previous [Windows 11 ARM64 report](windows-0.2.2-vm-regression.md) covers 0.2.2. The results below do not establish Windows 11 performance, Narrator speech, provider authentication or paid turn delivery on 0.2.3.

| File | SHA-256 |
| --- | --- |
| Rafu.exe | `ca9ced82c16f2ac9b517e1f69abb0910cfdcf2f9bb58cd2faef20ca28e34779f` |
| Rafu-0.2.3-Windows-x64.zip | `bd1c2280093a6ddc1ae1a83bb6aea8920a420445dd1aab3a09aab29c4aade231` |

Use a separate folder. Close Rafu and back up the Rafu directory under %LOCALAPPDATA% before testing a copy of an old workspace. Compare the ZIP digest with Get-FileHash, extract it, then run `powershell.exe -NoProfile -File .\CheckPackage.ps1` from that folder. The data directory is shared between versions. To roll back, close the new version and restore the backup before launching an older version.

## Evidence

- **Windows Server 2022 x64, MSVC** · 138 tests passed. The [runner](windows-0.2.3-evidence/native.json) inspected imports, compared all extracted files to the originals, ran loader and path checks under Windows PowerShell and PowerShell 7 and ran a further transport check with four copies of the downloaded EXE. [Test and digest notices](windows-0.2.3-evidence/native-results.txt) · [archive metadata](windows-0.2.3-evidence/artifact.json)
- **Windows GNU x64 under Wine 10** · [138 tests passed](windows-0.2.3-evidence/wine.txt) with Rust 1.94.0. The suite includes opt-in process tests and runs the channel fixtures through the separate GNU executable. Wine emitted “Invalid function” console diagnostics. The tests and independent on-disk marker checks passed. All screenshots below use this build and synthetic data.
- **Linux** · [134 tests passed](windows-0.2.3-evidence/linux.txt). [PowerShell 7.7.1](windows-0.2.3-evidence/powershell.txt) checked script syntax, foreground guards, window selection, loader errors and accessibility output redaction. These checks use test doubles for Windows desktop input.

## Guest follow-up and acceptance

| Area | This version | Further test |
| --- | --- | --- |
| Terminal creation and groups (WIN-20) | [New terminal on the empty board](windows-0.2.3-evidence/home.png), [first prompt](windows-0.2.3-evidence/terminal.png), Ctrl+T and + Terminal produced [four live shells](windows-0.2.3-evidence/four-live.png). All four wrote [separate markers](windows-0.2.3-evidence/markers.txt). [Running](windows-0.2.3-evidence/list.png) and [saved](windows-0.2.3-evidence/terminal-list.png) rows align. The grouped pane 14 test passed. | Repeat split and compact selection at guest DPI. |
| Fit and navigation (WIN-07, WIN-09) | Tidy cards arranged [14](windows-0.2.3-evidence/grid14.png), [20](windows-0.2.3-evidence/grid20.png) and [64](windows-0.2.3-evidence/grid64.png) saved roles at 1280 × 709. [Selecting 64](windows-0.2.3-evidence/role64.png) left it stopped. [Compact view](windows-0.2.3-evidence/compact.png) retained all 20 at 920 × 591. The tests cover manual layouts, undo, hidden tabs and repeated resize with valid drawing geometry. | Test active processes and long custom names. The earlier single-frame streak did not recur here. Its cause remains unknown. |
| Accessibility (WIN-10) | Tests check labels and control bounds for agent setup, the split editor, Meetings, Files and the Ensemble. Tests exercise hidden-tab selection and sidebar resizing via AccessKit. Scale checks cover 100%, 150% and 200%. | Use the packaged Accessibility.ps1 with -ProcessId and -ObserveFocusSeconds 30. Check unnamed controls, keyboard order and spoken output in Narrator. |
| Grok Build and discovery (WIN-03, WIN-02, WIN-08) | Grok Build replaces Cursor. Existing Cursor roles stay inactive until reassigned. The [installed fixture](windows-0.2.3-evidence/grok-detected.png) was found without PATH. Check sign-in showed [Signed out](windows-0.2.3-evidence/grok-signout.png) for exit 0 with isAuthenticated false. Tests cover success, failure, timeout, malformed output, installation overrides, native and Node launches. | Check the real CLI version and sign-in inside a visible terminal. No Cursor support claim. |
| Startup and folder safety (WIN-04, WIN-19) | The code checks local drive types before and after resolution. UNC, device, mapped, unknown and missing drive cases have path or classification tests. Cline and Kimi fixtures check CMD descendants in Unicode folders. No direct VC++ redistributable imports. The package check now lists matching runtime files. | Run on clean x64 and Arm64 images. Check a real mapped drive and trusted CLI writes. The file inventory cannot prove a clean machine. |
| Restore, rename and OpenCode (WIN-05, WIN-06, WIN-11) | Stopped identities, profile matching, rename validation, detached shared service and private job tests passed. | Verify actual installed versions and process lifetime on Windows 11. |
| Search, Git, Meetings and Unicode (WIN-12, WIN-13, WIN-14, WIN-21) | Unsaved replacements, stale results, local Git remotes, partial commits, meeting previews, export and distinct CJK rendering and saving passed. | No microphone or system audio, live meeting send, or IME exercise. |
| Foreground, usage, resume and UTC (WIN-15 to WIN-18) | Simulated focus loss, local usage deduplication, saved-role targeting and UTC boundary checks passed. | Repeat the interactive smoke script in both shells. Check against new guest session records. |

## Live links and AI configuration (WIN-01)

The [optional Claude wake setting](windows-0.2.3-evidence/wake.png) is off by default. It adds the local Rafu development channel for new interactive Claude sessions only. Ask is the initial policy. The CLI handles trust, tool permissions and scheduling. No client receives keystrokes from the broker.

The test uses two isolated pairs. One sender creates a fresh random challenge after its recipient starts waiting. A synthetic recipient wakes on the ID alone, fetches and acknowledges the exact item, appends a fresh random value and replies. The first sender receives that reply without a second prompt. The other pair exchanges a separate message. The [transport tests](../../windows/src/links/transport.rs) cover denial, retry, delayed receipt, stale notices, timeout, disconnect, restart, Off and loop prevention. The helper test verifies Rafu's side of the protocol. It cannot prove Claude accepted a channel.

For a live retest, use two disposable, signed-in Claude roles with permission for billable turns. Enable both link options before starting. Review the Claude prompts and connect the two IDs in Terminals. Check denial in Ask. With Allow, ask only the sender to send a new challenge. Leave the recipient idle. Confirm the recipient returns a fresh response without manual inbox instructions. Verify both acknowledgements and that further automatic sends wait for review. Repeat while busy and after disconnect. Record channel consent and CLI version separately from the Rafu status. Do not record credentials or private transcripts.

[Provider transport tests](../../windows/src/git/draft.rs) use a loopback server and fake keys for OpenAI, compatible Responses and Chat Completions, Anthropic and Gemini. They check request previews, authentication headers, replies, streaming, redaction and redirect refusal. They do not verify model entitlement, payment, remote availability or a real API key. See [agent verification](../../windows/AGENTS-TESTS.md) and [remaining platform differences](../../windows/PARITY.md).

See the [0.2.4 verification report and guest retest steps](windows-0.2.4-qa.md) for the next build.
