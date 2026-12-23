[CmdletBinding()]
param(
    [switch]$Run,
    [switch]$DebugBuild,
    [switch]$Watch,
    [string]$Folder = (Get-Location).Path
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$start = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Folder)

function Get-SourceStamp {
    $sources = Get-ChildItem -LiteralPath 'src', 'ui/src' -File -Recurse
    $manifests = Get-Item -LiteralPath 'Cargo.toml', 'Cargo.lock', 'ui/Cargo.toml', 'ui/Cargo.lock',
        'ui/build.rs', 'ira-files.png'
    ($sources + $manifests | Sort-Object FullName | ForEach-Object {
        "$($_.FullName)|$($_.LastWriteTimeUtc.Ticks)|$($_.Length)"
    }) -join "`n"
}

function Stop-WatchedWindow($process) {
    if ($null -ne $process -and -not $process.HasExited) {
        if (-not $process.CloseMainWindow() -or -not $process.WaitForExit(2000)) {
            $process.Kill()
            $process.WaitForExit()
        }
    }
}

function Invoke-WatchedBuild {
    # Keep the running executable separate so Cargo can replace its output on Windows.
    $sessionDir = Join-Path ([IO.Path]::GetTempPath()) "irafiles-watch-$([guid]::NewGuid())"
    [void][IO.Directory]::CreateDirectory($sessionDir)
    $sessionExe = Join-Path $sessionDir 'irafiles-ui.exe'
    # Double trailing backslashes before the Windows command-line closing quote.
    $folderArgument = '"' + ($start -replace '(\\+)$', '$1$1') + '"'
    $process = $null
    $previous = $null
    try {
        Write-Host 'Watching Rust sources and Cargo manifests. Press Ctrl+C to stop.'
        while ($true) {
            $stamp = Get-SourceStamp
            if ($stamp -eq $previous) {
                Start-Sleep -Milliseconds 400
                continue
            }
            Start-Sleep -Milliseconds 200
            $previous = Get-SourceStamp
            $artifact = $null
            & {
                # Windows PowerShell can turn redirected native stderr into error records.
                $ErrorActionPreference = 'Continue'
                cargo build @arguments --message-format=json-render-diagnostics 2>&1
            } | ForEach-Object {
                if ($_ -is [string] -and $_.StartsWith('{')) {
                    $message = ConvertFrom-Json -InputObject $_
                } else {
                    Write-Host $_
                    return
                }
                if ($message.reason -eq 'compiler-message') {
                    Write-Host -NoNewline $message.message.rendered
                } elseif ($message.reason -eq 'compiler-artifact' -and
                    $message.target.name -eq 'irafiles-ui' -and $message.executable) {
                    $artifact = $message.executable
                }
            }
            if ($LASTEXITCODE -ne 0 -or -not $artifact) {
                Write-Warning 'Build failed. Waiting for the next change.'
                continue
            }
            Stop-WatchedWindow $process
            Copy-Item -LiteralPath $artifact -Destination $sessionExe -Force
            $process = Start-Process -FilePath $sessionExe -WorkingDirectory $root `
                -ArgumentList $folderArgument -PassThru
            Write-Host "Opened updated window (PID $($process.Id))."
        }
    } finally {
        Stop-WatchedWindow $process
        if (Test-Path -LiteralPath $sessionExe) { Remove-Item -LiteralPath $sessionExe }
        Remove-Item -LiteralPath $sessionDir
    }
}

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
    if (-not $DebugBuild -and -not $Watch) { $arguments += '--release' }
    if ($Watch) {
        Invoke-WatchedBuild
    } elseif ($Run) {
        if ($PSBoundParameters.ContainsKey('Folder')) {
            cargo run @arguments -- $start
        } else {
            cargo run @arguments
        }
    } else {
        cargo build @arguments
    }
    if ($LASTEXITCODE) { throw "Cargo exited with code $LASTEXITCODE." }
} finally {
    Pop-Location
}
