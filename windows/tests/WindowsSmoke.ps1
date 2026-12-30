# Run beside Rafu.exe in an interactive Windows 11 session.
# -CheckOnly resolves and hashes the executable. It never starts a process.
[CmdletBinding()]
param(
    [string]$Executable,
    [switch]$CheckOnly
)

$ErrorActionPreference = 'Stop'
$folder = Join-Path ([System.IO.Path]::GetTempPath()) ("Rafu test " + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $folder
$report = [ordered]@{
    DateUTC = [DateTime]::UtcNow.ToString('o')
    PowerShell = $PSVersionTable.PSVersion.ToString()
    Windows = [System.Environment]::OSVersion.VersionString
    Architecture = $env:PROCESSOR_ARCHITECTURE
    Mode = if ($CheckOnly) { 'Path and hash only' } else { 'Foreground' }
    Stage = 'Resolve executable'
    Result = 'FAIL'
}

function Wait-RafuWindow {
    # Wait only before the first input. Never activate a process or refocus
    # the test window if the user switches to a different application.
    $startup = [Diagnostics.Stopwatch]::StartNew()
    do {
        if ($app.HasExited) {
            $code = $app.ExitCode.ToString('X8')
            $report.StartupExitCode = "0x$code"
            if ($code -eq 'C0000135') {
                throw 'The Windows loader could not find a required DLL. Check the ZIP hash and extract the full package.'
            }
            throw "Rafu exited before it showed a window (0x$code)."
        }
        $handle = Get-RafuActiveWindow $app.Id
        if ($handle -ne [IntPtr]::Zero) { return $handle }
        if ($app.WaitForExit(100)) { continue }
    } until ($startup.Elapsed.TotalSeconds -ge 20)
    throw 'No visible Rafu test window in the foreground. Check the desktop and leave the window in front.'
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
        Assert-RafuForeground
        if (Test-Path -LiteralPath $marker) {
            $value = Get-Content -LiteralPath $marker -Raw -ErrorAction SilentlyContinue
            if ($value -and $value.Trim() -eq "RafuTerminalOK$Number") { return 'PASS' }
        }
        Start-Sleep -Milliseconds 250
    }
    throw "Terminal $Number failed to write the expected result in $folder"
}

try {
    # Windows PowerShell can leave PSScriptRoot empty during parameter binding.
    # Resolve the package directory here. Never guess from the current directory.
    if (-not $PSBoundParameters.ContainsKey('Executable')) {
        $base = $PSScriptRoot
        if (-not $base) { $base = [IO.Path]::GetDirectoryName($PSCommandPath) }
        if (-not $base) { $base = [IO.Path]::GetDirectoryName($MyInvocation.MyCommand.Path) }
        if (-not $base) { throw 'Cannot find the script directory. Supply -Executable with the full path to Rafu.exe.' }
        $Executable = Join-Path $base 'Rafu.exe'
    }
    $exe = (Resolve-Path -LiteralPath $Executable).ProviderPath
    if ([IO.Path]::GetExtension($exe) -ne '.exe' -or -not [IO.File]::Exists($exe)) {
        throw 'Supply a path to a Rafu executable file (.exe).'
    }
    $report.ExecutableSHA256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
    if ($CheckOnly) {
        $report.Result = 'RESOLVED'
        return
    }
    $report.Stage = 'Prepare interactive desktop'
    Set-Content -LiteralPath (Join-Path $folder 'sample.txt') -Value 'Rafu test document' -Encoding UTF8
    Set-Content -LiteralPath (Join-Path $folder 'desktop.ini') -Value '[Rafu test]' -Encoding Unicode
    . (Join-Path $PSScriptRoot 'RafuWindow.ps1')
    $keyboard = New-Object -ComObject WScript.Shell
    $report.Stage = 'Start Rafu'
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $app = Start-Process -FilePath $exe -ArgumentList ('"' + $folder + '"') -PassThru
    $report.ProcessId = $app.Id
    # Input-idle is a timing metric. It may refer to the event window.
    try {
        if ($app.WaitForInputIdle(30000)) { $report.InputIdleMilliseconds = $timer.ElapsedMilliseconds }
    } catch [InvalidOperationException] {
        if (-not $app.HasExited) { throw }
    }
    $report.Stage = 'Find visible Rafu window'
    $target = Wait-RafuWindow
    $report.ForegroundHandle = $target.ToInt64()
    $report.VisibleWindowMilliseconds = $timer.ElapsedMilliseconds
    # Allow the first frame to complete. Keep the exact handle for both tests.
    Start-Sleep -Milliseconds 1000
    Assert-RafuForeground
    $report.InitialWorkingSetMiB = [math]::Round($app.WorkingSet64 / 1MB, 1)
    $report.Stage = 'First terminal'
    $report.FirstTerminal = Test-RafuShell 1
    $report.Stage = 'Second terminal'
    $report.SecondTerminal = Test-RafuShell 2
    $report.Stage = 'Save layout'
    Send-RafuKeys '^s'
    Start-Sleep -Seconds 1
    Assert-RafuForeground
    $report.WithTerminalsWorkingSetMiB = [math]::Round($app.WorkingSet64 / 1MB, 1)
    $report.PrivateBytesMiB = [math]::Round($app.PrivateMemorySize64 / 1MB, 1)
    $report.Stage = 'Complete'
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
