# Windows agent checks

This note covers the 0.2.4 test build. See the [Windows QA register](../docs/issues/windows-0.2.0-qa.md) for the original Windows 11 observations.

## Discovery and readiness

**Agents → Refresh** checks the local installation again. **Executable location → Apply** saves a manual choice. Clear it and apply to restore automatic discovery. A missing manual choice stops launch. For an npm installation, the matching global `.cmd` file identifies the installation directory. Rafu never executes that script. It reads a bounded package manifest and selects a known native executable or a known JavaScript entry with Node.js.

The following layouts come from the published npm package metadata and launcher files. Rafu supports nested and hoisted platform dependencies.

| Package | Windows layout checked |
| --- | --- |
| [Gemini CLI 0.74.1](https://registry.npmjs.org/@google/gemini-cli/0.74.1) | `bundle/gemini.js` via Node.js. Older manifests can select `dist/index.js`. |
| [Codex 0.180.0](https://registry.npmjs.org/@openai/codex/0.180.0) | `@openai/codex-win32-{x64,arm64}/vendor/<target>/bin/codex.exe`. Earlier layouts can use the `codex` subdirectory. |
| [Cline 3.0.77](https://registry.npmjs.org/cline/3.0.77) | `@cline/cli-windows-{x64,arm64}/bin/cline.exe` |
| [Claude Code 2.1.356](https://registry.npmjs.org/@anthropic-ai/claude-code/2.1.356) | `@anthropic-ai/claude-code-win32-{x64,arm64}/claude.exe` or the installed native `bin/claude.exe` |

Rafu checks the Windows PE header and machine type. It queries the host with `IsWow64Process2`. On Arm64 with x64 Rafu running under emulation, it prefers the Arm64 package and permits x64. These checks do not verify publisher signatures, installed versions or sign-in. Use trusted installations outside the workspace. Meeting text requires native Codex or Claude Code. Rafu checks the program before review and again before send.

**Cursor CLI** uses a Windows distribution listed in the [ACP registry](https://github.com/agentclientprotocol/registry/blob/main/cursor/agent.json) and [Scoop manifest](https://github.com/ScoopInstaller/Main/blob/master/bucket/cursor-cli.json). The [Windows distribution check](https://github.com/ameetdeshpande/rafu/actions/runs/52814311446) verified x64 2026.12.29-c9d2c23 and ran version and help. Rafu checks `%LOCALAPPDATA%\cursor-agent`, trusted PATH directories or a manual `cursor-agent.cmd`. It requires the paired PowerShell marker and launches bundled `node.exe` with the matching `index.js` directly. The package can sit in the installation folder or a dated version subdirectory. The desktop editor, generic agent aliases and arbitrary scripts do not qualify. Use a trusted installation. Discovery does not validate publisher signatures. The agent owns authentication. Login and model listing can contact Cursor. Older Cursor roles stay stopped until you select Cursor CLI and save the lineup.

**Grok Build** remains available. Rafu looks for a trusted native `grok.exe`, including `%USERPROFILE%\.grok\bin\grok.exe` when PATH is stale. **Show first** remembers the selected agent without starting a process.

**CLI detected** only confirms a local installation. Select **Check sign-in** to run `grok whoami --format json`. The CLI may contact xAI. The result uses only the `isAuthenticated` boolean. Exit code zero can mean signed out. Missing or malformed output, a timeout or a nonzero exit leaves the state unknown. Use **Start terminal** for interactive login. **List models** can contact the provider. Check again after login.

## Account and data boundaries

- Codex and Claude Code support named account folders. A saved terminal card keeps its role, CLI and profile name. A fresh start looks up the profile by name. Saved lineup cards keep their per-role model, including an explicitly blank CLI default. Missing profiles block startup.
- Each CLI handles sign-in. The launcher clears inherited API keys and shell initialization variables. Sign-in, model lists and interactive sessions can contact the provider when the user starts them.
- Model IDs are available for the supported tools except Kimi, which uses its own selector. Grok uses --model and the visible models command. Codex can read a local model cache. OpenCode and Antigravity have explicit model-list commands.
- History imports local, workspace-matched Codex, Claude Code and Antigravity sessions. Usage reads those records and can show local OpenCode costs across projects. A saved Codex limit snapshot may be stale. The app makes no live quota check. Other tools need their own history and usage views.

## Synthetic process check

Run from the Windows crate directory with a Rust toolchain in PowerShell.

```powershell
$dir = New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))
$env:RAFU_CLI_PROBE_EXE = Join-Path $dir.FullName 'cli_probe.exe'
rustc --edition 2024 src/agents/cli_probe.rs -o $env:RAFU_CLI_PROBE_EXE
if ($LASTEXITCODE) { throw 'Probe compilation failed' }
cargo test --release --locked windows_synthetic_roster_launch -- --ignored --nocapture
```

The opt-in test copies only the probe to isolated program paths. It uses the terminal launcher and ConPTY to run version and start arguments in local paths with spaces and Unicode. The probe and its child each create a relative marker. The Cline and Kimi fixtures also start the system CMD with an inherited working directory and check a third marker. The nested command is fixed. No project data enters its arguments.

With the same probe, run `cargo test --release --locked opencode_close_distinguishes_shared_and_private_helpers -- --ignored`. A synthetic frontend and detached helper report readiness through loopback sockets. Closing a normal terminal must leave its helper responsive. Closing a private terminal must stop both processes in its private job. The test then asks its surviving synthetic helper to exit. It does not query or stop a real service. The test checks both files and the argument vector.

The synthetic roster covers seven native fixtures and three Node fixtures. It exercises 22 visible launches including Grok help and model listing, plus a separate signed-out Grok account check. Run `cargo test --release --locked cursor_terminal_package -- --ignored` with the same probe for five additional synthetic Cursor CLI actions. To explicitly test the pinned Cursor archive on a disposable Windows runner, set RAFU_TEST_CURSOR_CMD to its extracted cursor-agent.cmd path. This selects only version and help. The Node fixtures check arguments without running JavaScript. Real accounts, model access, quotas, hooks and live channel delivery require separate checks.

For the bidirectional bridge, set `$env:RAFU_TEST_MCP_BRIDGE_EXE` to the full path of a trusted extracted Rafu.exe. Run `cargo test --locked --release automatic_channels_wake_an_idle_pair_and_return_a_fresh_reply -- --nocapture`. The test runs four local helpers, two independent pairs and a fresh synthetic challenge and reply. No provider receives a request. This tests the Rafu transport only.

## Claude usage, dates and resume

The local Claude count includes input, cache creation, cache reads and output once per distinct assistant message ID. The additional scan reads up to 8 MiB per matching file and 64 MiB per scan on a worker. Treat partial counts as incomplete. Unknown means Rafu did not find enough data. A recorded zero is displayed separately. Local token counts do not measure an account balance or an invoice.

Zoned timestamps use UTC for display, ordering and date filters. Times without an offset have an unknown zone. In History, select **Resume in terminal**. Confirm a new card or choose the exact stopped role for the same CLI and profile. This is a user choice. The account cannot establish a unique role. Reconnect links manually in Terminals. No pending requests follow a resumed role.
