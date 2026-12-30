# Run beside Rafu.exe in an interactive Windows 11 session.
[CmdletBinding()]
param([string]$Executable = (Join-Path $PSScriptRoot 'Rafu.exe'))
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$folder = Join-Path ([System.IO.Path]::GetTempPath()) ("Rafu test " + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $folder
Set-Content -LiteralPath (Join-Path $folder 'sample.txt') -Value 'Rafu test document' -Encoding UTF8
Set-Content -LiteralPath (Join-Path $folder 'desktop.ini') -Value '[Rafu test]' -Encoding Unicode
if (-not ('RafuForeground' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class RafuForeground {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
}
'@
}
$keyboard = New-Object -ComObject WScript.Shell
function Send-RafuKeys([string]$Keys) {
    $app.Refresh()
    if ($app.HasExited -or $app.MainWindowHandle -eq [IntPtr]::Zero -or
        [RafuForeground]::GetForegroundWindow() -ne $app.MainWindowHandle) {
        throw 'Rafu lost focus. Run again and leave the test window in front.'
    }
    $keyboard.SendKeys($Keys)
}
function Test-RafuShell([int]$Number) {
    $marker = Join-Path $folder "terminal-$Number.txt"
    Send-RafuKeys '^t'
    Start-Sleep -Milliseconds 1700
    # Check the target window before each key. Only send a fixed harmless command.
    foreach ($letter in "echo RafuTerminalOK$Number > terminal-$Number.txt".ToCharArray()) {
        Send-RafuKeys ([string]$letter)
        Start-Sleep -Milliseconds 40
    }
    Send-RafuKeys '{ENTER}'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt 25) {
        if (Test-Path -LiteralPath $marker) {
            $value = Get-Content -LiteralPath $marker -Raw -ErrorAction SilentlyContinue
            if ($value -and $value.Trim() -eq "RafuTerminalOK$Number") { return 'PASS' }
        }
        Start-Sleep -Milliseconds 250
    }
    throw "Terminal $Number failed to write the expected result in $folder"
}
$report = [ordered]@{
    DateUTC = [DateTime]::UtcNow.ToString('o')
    Windows = [System.Environment]::OSVersion.VersionString
    Architecture = $env:PROCESSOR_ARCHITECTURE
    ExecutableSHA256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    Result = 'FAIL'
}
$timer = [Diagnostics.Stopwatch]::StartNew()
try {
    $app = Start-Process -FilePath $exe -ArgumentList ('"' + $folder + '"') -PassThru
    if (-not $app.WaitForInputIdle(30000)) { throw 'No input-ready window after 30 seconds.' }
    $app.Refresh()
    $report.InputIdleMilliseconds = $timer.ElapsedMilliseconds
    $null = $keyboard.AppActivate($app.Id)
    Start-Sleep -Milliseconds 2000
    $app.Refresh()
    $report.InitialWorkingSetMiB = [math]::Round($app.WorkingSet64 / 1MB, 1)
    $report.FirstTerminal = Test-RafuShell 1
    $report.SecondTerminal = Test-RafuShell 2
    Send-RafuKeys '^s'
    Start-Sleep -Seconds 1
    $app.Refresh()
    $report.WithTerminalsWorkingSetMiB = [math]::Round($app.WorkingSet64 / 1MB, 1)
    $report.PrivateBytesMiB = [math]::Round($app.PrivateMemorySize64 / 1MB, 1)
    $report.Result = 'PASS'
} catch {
    $report.Failure = $_.Exception.Message
    throw
} finally {
    $resultFile = Join-Path $folder 'windows-test.json'
    $report | ConvertTo-Json | Set-Content -LiteralPath $resultFile -Encoding UTF8
    [pscustomobject]$report | Format-List
    Write-Host "Test report: $resultFile"
}
