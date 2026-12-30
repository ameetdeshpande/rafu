# Run with Windows PowerShell 5.1 and PowerShell 7. No access to the keyboard.
$ErrorActionPreference = 'Stop'
foreach ($file in 'Accessibility.ps1','RafuWindow.ps1','WindowsSmoke.ps1') {
    $errors = $null
    $tokens = $null
    $ast = [Management.Automation.Language.Parser]::ParseFile(
        (Join-Path $PSScriptRoot $file), [ref]$tokens, [ref]$errors)
    if ($errors.Count) { throw ($errors | Out-String) }
    if ($file -eq 'Accessibility.ps1') {
        $read = $ast.Find({param($item)
            $item -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $item.Name -eq 'Get-RafuControlSummary'
        }, $true)
        . ([scriptblock]::Create($read.Extent.Text))
    }
    if ($file -eq 'WindowsSmoke.ps1') {
        # Load only the helpers. Never run the interactive part in CI.
        $helpers = $ast.FindAll({param($item)
            $item -is [Management.Automation.Language.FunctionDefinitionAst] -and
            $item.Name -in 'Wait-RafuWindow','Test-RafuShell'
        }, $true)
        if ($helpers.Count -ne 2) { throw 'Missing smoke test helper' }
        foreach ($helper in $helpers) { . ([scriptblock]::Create($helper.Extent.Text)) }
    }
}
. (Join-Path $PSScriptRoot 'RafuWindow.ps1')

function Test-Window([int]$Owner = 7, [string]$Title = 'Rafu  0.2.2', [string]$Class = 'Window Class',
        [bool]$Visible = $true, [bool]$Enabled = $true, [bool]$Minimized = $false, [int]$Width = 1250) {
    [RafuTestWindow]::Accept(7,$Owner,$Title,$Class,$Visible,$Enabled,$Minimized,$Width,820)
}
if (-not (Test-Window)) { throw 'Rejected a valid versioned window' }
if ((Test-Window -Owner 8) -or (Test-Window -Title '') -or (Test-Window -Title 'Rafu test') -or
    (Test-Window -Class 'Winit Thread Event Target') -or (Test-Window -Visible $false) -or
    (Test-Window -Enabled $false) -or (Test-Window -Minimized $true) -or (Test-Window -Width 0)) {
    throw 'Accepted an invalid input target'
}
if ($env:OS -eq 'Windows_NT') {
    # Check the P/Invoke signatures without selecting a user process.
    if ([RafuTestWindow]::Find(-1) -ne [IntPtr]::Zero -or
        [RafuTestWindow]::Active(-1) -ne [IntPtr]::Zero) { throw 'Unexpected window' }
}
Write-Output "PowerShell $($PSVersionTable.PSVersion) syntax and window selection PASS"

$app = [pscustomobject]@{Id=7; HasExited=$false; Active=[IntPtr]::Zero; ExitCode=-1073741515}
$app | Add-Member -MemberType ScriptMethod -Name Refresh -Value {}
$app | Add-Member -MemberType ScriptMethod -Name WaitForExit -Value {
    param($ms)
    $this.Active = [IntPtr]77
    return $false
}
$keyboard = [pscustomobject]@{Typed=''}
$keyboard | Add-Member -MemberType ScriptMethod -Name SendKeys -Value {param($keys) $this.Typed += $keys}
function Get-RafuActiveWindow([int]$ProcessId) {
    if ($ProcessId -ne 7) { throw 'Wrong owner' }
    $app.Active
}
$target = Wait-RafuWindow
if ($target -ne [IntPtr]77) { throw 'Failed to wait for the visible window' }
Send-RafuKeys 'A'
foreach ($handle in 0,78) {
    $app.Active = [IntPtr]$handle
    try { Send-RafuKeys 'B'; throw 'Accepted a changed focus target' }
    catch { if ($_.Exception.Message -notlike '*lost focus*') { throw } }
}
if ($keyboard.Typed -ne 'A') { throw 'Sent input to a different handle' }
$app.Active = $target
$app.HasExited = $true
$report = @{}
try { Wait-RafuWindow; throw 'Accepted an exited process' }
catch { if ($report.StartupExitCode -ne '0xC0000135') { throw } }
Write-Output 'Delayed foreground, focus loss and missing DLL diagnostics PASS'

function Test-SyntheticMarkers {
    # No file I/O. Exercise the command and marker checks for both panes.
    $app.HasExited = $false
    $folder = [IO.Path]::GetTempPath()
    function Start-Sleep([int]$Milliseconds) {}
    function Test-Path([string]$LiteralPath) {
        if ($LiteralPath -ne (Join-Path $folder "terminal-$pane.txt")) { throw 'Wrong marker path' }
        return $true
    }
    function Get-Content([string]$LiteralPath,[switch]$Raw,[string]$ErrorAction) {
        if ($keyboard.Typed -ne "^techo RafuTerminalOK$pane > terminal-$pane.txt{ENTER}") {
            throw 'Wrong test command'
        }
        return "RafuTerminalOK$pane "
    }
    foreach ($pane in 1,2) {
        $keyboard.Typed = ''
        if ((Test-RafuShell $pane) -ne 'PASS') { throw 'Wrong marker' }
    }
}
Test-SyntheticMarkers
Write-Output 'Two synthetic marker checks PASS. No desktop input sent.'


$control = [pscustomobject]@{
    ControlType = @{ProgrammaticName = 'ControlType.TabItem'}
    Name = 'Terminals'
    IsEnabled = $true
    IsKeyboardFocusable = $true
    HasKeyboardFocus = $true
    IsOffscreen = $false
}
$row = Get-RafuControlSummary $control 2 $true
if ($row.Name -ne 'Terminals' -or -not $row.Selected -or -not $row.Focused -or $row.Id -ne 2) {
    throw 'Lost public UI Automation control details'
}
$control.Name = 'private synthetic document'
$row = Get-RafuControlSummary $control 3 'unsupported'
if ($row.Name -ne '[redacted]' -or $null -ne $row.Selected) { throw 'Unsafe UI Automation report' }
Write-Output 'Synthetic UI Automation control states and redaction PASS'
