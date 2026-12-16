[CmdletBinding()]
param(
    [switch]$Run,
    [switch]$DebugBuild,
    [string]$Folder = (Get-Location).Path
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$start = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Folder)
Push-Location -LiteralPath $root
try {
    if (-not $env:VCToolsInstallDir) {
        $locator = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
        $vs = & $locator -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if (-not $vs) { throw 'Install Visual Studio C++ Build Tools and the Windows SDK.' }
        $setup = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
        $lines = & cmd.exe /d /c ('"' + $setup + '" >nul && set')
        if ($LASTEXITCODE) { throw 'Unable to initialize the Visual Studio environment.' }
        foreach ($line in $lines) {
            if ($line -match '^([^=]+)=(.*)$') {
                [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2], 'Process')
            }
        }
    }
    $arguments = @('--manifest-path', 'ui/Cargo.toml', '--locked')
    if (-not $DebugBuild) { $arguments += '--release' }
    if ($Run) {
        cargo run @arguments -- $start
    } else {
        cargo build @arguments
    }
    if ($LASTEXITCODE) { throw "Cargo exited with code $LASTEXITCODE." }
} finally {
    Pop-Location
}
