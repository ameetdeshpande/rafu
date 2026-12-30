# Rafu 0.2.2 · Windows test report

30 December 2026 · Portable x64 test build · Branch `windows`

The [0.2.1 guest rerun](windows-0.2.1-vm-retest.md) on Windows 11 ARM64 is the baseline. It recorded 13 passes, three partial results, three failures, a startup dependency and one blocked CLI. Keep those observations with that version. This report covers the new code. It makes no new Windows 11, signed-in provider or hardware claims.

## Build and installation

[Original CI package](https://github.com/ameetdeshpande/rafu/actions/runs/52798720752/artifacts/18260617804) · [Actions run](https://github.com/ameetdeshpande/rafu/actions/runs/52798720752) · [Source e1d916a85eafb5a88dc44436adb088f126d843a7](https://github.com/ameetdeshpande/rafu/commit/e1d916a85eafb5a88dc44436adb088f126d843a7)

The [GitHub prerelease](https://github.com/ameetdeshpande/rafu/releases/tag/windows-v0.2.2) provides the verified [Rafu.exe](https://github.com/ameetdeshpande/rafu/releases/download/windows-v0.2.2/Rafu.exe), [portable ZIP](https://github.com/ameetdeshpande/rafu/releases/download/windows-v0.2.2/Rafu-0.2.2-Windows-x64.zip) and checksums. The [publication job](https://github.com/ameetdeshpande/rafu/actions/runs/52808720844) verified both hashes. The [original Actions artifact](windows-0.2.2-evidence/artifact.json) expires on 13 January 2027. See the subsequent [Windows 11 ARM64 regression](windows-0.2.2-vm-regression.md) for guest results.

| File | SHA-256 |
| --- | --- |
| Rafu-0.2.2-Windows-x64.zip | `40fd91c05c92293922c0e6175e29c7e9d28185206158a9e4886879f1f2857e75` |
| Rafu.exe | `cb976ba200016f637ee562a192e931fed4e13372725d6da701c4c934a6c42d29` |

1. Download the ZIP. Run `Get-FileHash -Algorithm SHA256 .\Rafu-0.2.2-Windows-x64.zip` and compare the full digest above.
2. Close Rafu. Back up `%LOCALAPPDATA%\Rafu` or use an isolated Windows account. Extract all files into a **new** directory. Keep 0.2.1 separate. Both versions use the same data folder.
3. In the new directory, run `powershell.exe -NoProfile -File .\CheckPackage.ps1`. It checks the version, EXE digest and Windows loader. Launch `Rafu.exe` normally. The build is unsigned. No administrator rights or separate VC++ installation are intended.
4. Open a disposable local folder. Press **Ctrl+T** or use **+ Terminal**. Test the old workspace only on a copy. For rollback, close Rafu, restore the backup and open the previous build.

## Evidence by platform

- [Native Windows Server 2022 x64](windows-0.2.2-evidence/native.json) passed 121 release tests. [Runner results and imports](windows-0.2.2-evidence/native-results.txt) show no Visual C++ redistributable dependency. The job downloaded the published artifact, compared every staged file by SHA-256, checked the version and source, and ran the extracted loader and path checks in Windows PowerShell and pwsh. The test did not start a graphical window on the runner.

- [Linux release suite](windows-0.2.2-evidence/linux.txt) passed 117 tests. [Windows GNU under Wine 10](windows-0.2.2-evidence/wine.txt) passed 121, including the opt-in CLI fixtures. Wine printed eight “Invalid function.” messages during console tests. The shell markers passed. The first nested CMD fixture failed because Wine parsed a slash in the command path. Constructing the executable path from separate Windows path components fixed the fixture. The final run used that correction.
- [PowerShell 7.7.1 on Linux](windows-0.2.2-evidence/powershell.txt) tested window identity, delayed foreground, focus loss, a missing DLL, marker commands and UI Automation report redaction with fixtures. No keys were sent by that test.
- Screenshots below use the same source with the GNU Windows toolchain under Wine. Its local test EXE SHA-256 is `55ad35f8bb5146e6c845b297a41fec0c38c11697d6d72276935b7364f045f201`. Use the MSVC hashes above for the downloadable package. All screen data is synthetic.

## Changed and blocked findings

| Finding | Change and result | Remaining guest check |
| --- | --- | --- |
| First launch (WIN-19) | [Static runtime configuration](../../windows/.cargo/config.toml), import inspection, versioned package and [loader check](../../windows/tests/CheckPackage.ps1). The loader check does not create a graphical window. | Start on fresh x64 and ARM64 Windows 11 images without the redistributable. Check the graphics driver and cold-start timing. Do not remove a runtime used by other apps. |
| Foreground input (WIN-15) | The [window guard](../../windows/tests/RafuWindow.ps1) checks the foreground handle, process, title, class, client dimensions and state. It rejects the untitled Winit target. It never activates a process by ID. It checks the same window before each input and stops on focus loss. [Tests](../../windows/tests/TestWindowsScripts.ps1) include simulated shell markers. | Repeat two cold starts per shell with powershell.exe and pwsh.exe. Verify both markers in each JSON report. Switch focus to an empty disposable window during a separate test and verify abort. |
| Grouped input (WIN-20) | [Minimum sizes and pane selection](../../windows/src/groups.rs) retain the split tree. Ctrl+T created six panes after eight cards. Distinct directories proved both intended markers went only to 14 at 510 and 1700 logical points at 200% scale. Every pane wrote a separate value at 100%. The unfocused frame wrote nothing. | Repeat at actual 200% desktop scaling. Exercise both the Terminals list and Show pane, then switch back to other panes. |
| Unicode names (WIN-21) | One [embedded font](../../windows/assets/README.md) serves both font families. Raster tests compare non-empty, distinct pixels for 工 and 作 at 100% and 200%. The save test modifies both buffers and writes only the selected file. | Test title, context menu, file actions and IME on Windows. The subset does not cover every Unicode character. |
| Working folder (WIN-04) | [Launch checks](../../windows/src/terminal/windows.rs) reject UNC, device and mapped network drives. Synthetic Cline and Kimi now also invoke CMD in the inherited spaced Unicode folder. The test checks its relative marker on version and start. | Check actual installed tools after trust only when authorized. No network share was mounted. Network drives are intentionally unsupported. |
| Accessibility (WIN-10) | [Terminal accessibility](../../windows/src/terminal.rs) exposes visible rows through AccessKit with a terminal role. The [UI Automation probe](../../windows/tests/Accessibility.ps1) filters to the visible test window, redacts names and traces focus by ID. | Run with `-ObserveFocusSeconds 30`. Check keyboard order, selected states and Narrator speech. Sampling can miss brief transitions. |
| OpenCode lifetime (WIN-11) | A [synthetic two-client test](../../windows/src/agents/discovery.rs) confirmed normal close stopped the frontend and its detached service still answered. Private close stopped its frontend and helper. The first service still answered until the test requested exit. | Compare two real shared clients and service status before and after closing each. Repeat private launches. Never terminate by process name. |
| Cursor Agent (WIN-03) | **Blocked.** The official [CLI guide](https://cursor.com/docs/cli/installation) returned HTTP 403 here. The [WinGet manifest](https://github.com/microsoft/winget-pkgs/tree/master/manifests/a/Anysphere/Cursor/3.37.7) identifies the editor. The launcher explains the difference and keeps unverified actions disabled. | Verify a vendor-supported native command and architectures, then check version and startup. No claim about unavailable future or regional installers. |

### Interactive checks

- With [14 running terminals](windows-0.2.2-evidence/fourteen.png), selecting the last one showed its label, cursor and [full prompt at 1250 × 820](windows-0.2.2-evidence/group14.png). After resizing to 920 × 591, different environment values in [pane 14](windows-0.2.2-evidence/group14-narrow.png) and [pane 9](windows-0.2.2-evidence/group9-narrow.png) produced the expected [marker files](windows-0.2.2-evidence/markers.txt). [Fit all](windows-0.2.2-evidence/fit-14.png) still showed all 14 cards.
- [Files, both tabs and the editor title](windows-0.2.2-evidence/files-tabs.png), [search results](windows-0.2.2-evidence/search.png) and the terminal directory listing showed distinct names. Saving 作.txt added one line. The contents of 工.txt stayed unchanged.

## Earlier guest passes

These are the 13 passes from the previous VM run and the current regression evidence. Repeat the external operations on Windows 11 when they are in scope. Test names are in the platform logs above.

| Area | 0.2.2 coverage and limits |
| --- | --- |
| Live links (WIN-01) | Synthetic request and reply, Ask, denial, duplicate retry, receipt, expiry, Off and disconnect passed. The status bar now indicates outstanding receipts. Fetching twice returns the same message until acknowledgement. Ask remains the default. A recipient must check the inbox. The previous live Claude exchange required prompts. No automatic wake-up or new live exchange was verified. |
| Gemini (WIN-02) and CLI discovery (WIN-08) | Upgrade, missing entry, architecture preference, synthetic roster and meeting preview checks passed. No real provider installation or authentication. |
| Restore (WIN-05) and rename (WIN-06) | Identity lookup, profile boundaries, stopped restore, validation, save and cancellation passed. |
| Fit all (WIN-07) and tab overflow (WIN-09) | Nested pane sizing, overview, active tab bounds and keyboard selection passed. Check the 20-card case at guest DPI. |
| Replace (WIN-12) and Git (WIN-13) | Buffer replacement, stale results, encoding, save conflicts, Git setup, partial commits and local remote tests passed. No real remote publishing. |
| Meetings (WIN-14) | Synthetic question and selection states, preview, cancellation and export passed. No microphone, system audio or paid request. |
| Usage (WIN-16), resume (WIN-17) and time (WIN-18) | Deduplication, repeated scans, profile matching, role selection and UTC date boundaries passed. The six- and eight-session live totals belong to the previous VM run. |

See [Windows coverage](../../windows/PARITY.md) for other differences from macOS. Repeat startup and working-set measurements in the same guest. The previous 124.3 MiB, 130.0 MiB and 229.1 MiB observations do not establish 0.2.2 performance.
