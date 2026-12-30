# Check the loader and package without opening the UI or starting a provider.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$exe = Join-Path $PSScriptRoot 'Rafu.exe'
$build = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'BUILD.json') | ConvertFrom-Json
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $build.exe_sha256) {
    throw 'Rafu.exe does not match this package. Extract the complete ZIP to a new folder.'
}
$actual = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
if ($actual -ne $build.version) { throw "Unexpected executable version $actual" }
# Record baseline evidence only. A file check cannot prove a clean image.
$system = [Environment]::GetFolderPath('System')
$present = @(Get-ChildItem -LiteralPath $system -Filter 'vcruntime140*.dll' -File | Select-Object -ExpandProperty Name)
Write-Output "Process architecture $env:PROCESSOR_ARCHITECTURE. System runtime files found $($present.Count) [$($present -join ', ')]."
$start = New-Object System.Diagnostics.ProcessStartInfo
$start.FileName = $exe
$start.Arguments = '--ensemble-mcp'
$start.UseShellExecute = $false
$start.EnvironmentVariables.Remove('RAFU_MCP_SESSION')
$child = [Diagnostics.Process]::Start($start)
try {
    if (-not $child.WaitForExit(15000)) {
        $child.Kill()
        throw 'Loader check timed out. Check Windows for a startup error dialog.'
    }
    if ($child.ExitCode -ne 0) {
        $code = '{0:X8}' -f $child.ExitCode
        $hint = switch ($code) {
            'C0000135' { 'A DLL is missing. Check Windows system files and extract the full package again.' }
            'C000007B' { 'Wrong processor type or damaged executable. Use Windows x64 or Windows 11 with x64 emulation.' }
            default { 'Check the Application log in Event Viewer.' }
        }
        throw "Rafu startup failed (0x$code). $hint"
    }
} finally {
    $child.Dispose()
}
Write-Output "Rafu $actual loader and SHA-256 passed. Graphics, keyboard input and providers require separate tests."
