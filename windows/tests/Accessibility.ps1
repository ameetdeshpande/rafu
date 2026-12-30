# Collect the control types and focus state of a dedicated Rafu test window.
# Use only a disposable workspace. Never collect text values or arbitrary labels.
[CmdletBinding()]
param([Parameter(Mandatory)][int]$ProcessId)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$p = Get-Process -Id $ProcessId
if ($p.ProcessName -ne 'Rafu' -or $p.MainWindowHandle -eq [IntPtr]::Zero) {
    throw 'Supply the process ID of a visible Rafu test window.'
}
$root = [Windows.Automation.AutomationElement]::FromHandle($p.MainWindowHandle)
$nodes = $root.FindAll([Windows.Automation.TreeScope]::Descendants,
    [Windows.Automation.Condition]::TrueCondition)
$public = @('Workspace','Toggle sidebar','Git','Terminals','Agents','Canvas','New terminal',
    'Start shell','Fresh agent','Files','Search','Meetings','Ask','Off','Allow','Deny',
    'Approve once','Save name','Cancel','Send test','Fit all','Start an agent terminal')
$rows = foreach ($node in $nodes) {
    $c = $node.Current
    if ($c.ProcessId -ne $ProcessId) { continue }
    [ordered]@{
        Role = $c.ControlType.ProgrammaticName
        Name = if ($public -contains $c.Name) { $c.Name } elseif ($c.Name) { '[redacted]' } else { '' }
        Enabled = $c.IsEnabled
        Focusable = $c.IsKeyboardFocusable
        Focused = $c.HasKeyboardFocus
        Offscreen = $c.IsOffscreen
    }
}
[ordered]@{
    Version = $p.MainModule.FileVersionInfo.ProductVersion
    DateUTC = [DateTime]::UtcNow.ToString('o')
    PowerShell = $PSVersionTable.PSVersion.ToString()
    Controls = @($rows)
} | ConvertTo-Json -Depth 4
if (-not ($rows | Where-Object { $_.Name -in $public })) {
    throw 'No known workspace controls found. Keep the test window open and check Narrator.'
}
