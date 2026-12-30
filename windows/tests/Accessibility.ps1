# Inspect a dedicated Rafu test window. This probe never sends input.
# Set -ObserveFocusSeconds to sample focus while you traverse the UI with Narrator.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][int]$ProcessId,
    [ValidateRange(0,120)][int]$ObserveFocusSeconds = 0
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'RafuWindow.ps1')
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$p = Get-Process -Id $ProcessId
$window = [RafuTestWindow]::Find($ProcessId)
if ($p.ProcessName -ne 'Rafu' -or $window -eq [IntPtr]::Zero) {
    throw 'Supply the process ID of one visible Rafu test window. Restore it if minimized.'
}
$root = [Windows.Automation.AutomationElement]::FromHandle($window)
$nodes = $root.FindAll([Windows.Automation.TreeScope]::Descendants,
    [Windows.Automation.Condition]::TrueCondition)
function Get-RafuControlSummary($c, [int]$id, $selected) {
    $public = @('Workspace','Toggle sidebar','Git','Terminals','Agents','Ensemble','Check sign-in','Tidy cards','New terminal',
        'Start shell','Fresh agent','Files','Search','Meetings','Ask','Off','Allow','Deny',
        'Approve once','Save name','Cancel','Send test','Fit all','Start an agent terminal')
    [ordered]@{
        Id = $id
        Role = $c.ControlType.ProgrammaticName
        Name = if ($public -ccontains $c.Name) { $c.Name } elseif ($c.Name) { '[redacted]' } else { '' }
        Enabled = $c.IsEnabled
        Focusable = $c.IsKeyboardFocusable
        Focused = $c.HasKeyboardFocus
        Offscreen = $c.IsOffscreen
        Selected = if ($selected -is [bool]) { $selected } else { $null }
    }
}

$index = @{}
$rows = @(foreach ($node in $nodes) {
    $c = $node.Current
    if ($c.ProcessId -ne $ProcessId) { continue }
    $id = $index.Count + 1
    $index[$node.GetRuntimeId() -join ','] = $id
    $selected = $node.GetCurrentPropertyValue([Windows.Automation.SelectionItemPattern]::IsSelectedProperty, $true)
    Get-RafuControlSummary $c $id $selected
})
# Report only IDs from the initial snapshot. No text, values or other windows.
# Sampling may miss brief transitions. It does not verify speech.
$trace = [Collections.Generic.List[int]]::new()
if ($ObserveFocusSeconds) {
    Write-Host "Focus the test window now. Use Tab and Shift+Tab for $ObserveFocusSeconds seconds."
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $last = $null
    foreach ($sample in 1..($ObserveFocusSeconds * 10)) {
        if ($timer.Elapsed.TotalSeconds -ge $ObserveFocusSeconds) { break }
        Start-Sleep -Milliseconds 100
        if ((Get-RafuActiveWindow $ProcessId) -ne $window) { $last = $null; continue }
        try {
            $node = [Windows.Automation.AutomationElement]::FocusedElement
            if (-not $node -or $node.Current.ProcessId -ne $ProcessId) { continue }
            $id = $index[$node.GetRuntimeId() -join ',']
            if ($id -and $id -ne $last) { $trace.Add($id) }
            $last = $id
        } catch [Windows.Automation.ElementNotAvailableException] {
            $last = $null
        }
    }
}
$focusable = @($rows | Where-Object { $_.Enabled -and $_.Focusable -and -not $_.Offscreen })
[ordered]@{
    Version = $p.MainModule.FileVersionInfo.ProductVersion
    DateUTC = [DateTime]::UtcNow.ToString('o')
    PowerShell = $PSVersionTable.PSVersion.ToString()
    Handle = $window.ToInt64()
    VisibleFocusable = $focusable.Count
    UnnamedFocusable = @($focusable | Where-Object { -not $_.Name }).Count
    FocusTrace = $trace.ToArray()
    Controls = $rows
} | ConvertTo-Json -Depth 4
if (-not ($rows | Where-Object { $_.Name -and $_.Name -ne '[redacted]' })) {
    throw 'No known workspace controls found. Keep the test window open and check Narrator.'
}
if ($ObserveFocusSeconds -and @($trace | Select-Object -Unique).Count -lt 2) {
    throw 'Did not observe focus on two distinct controls. Check keyboard access and repeat with Narrator.'
}
