param(
    [switch]$VerifyRollback,
    [string]$NetworkFolder
)

$ErrorActionPreference = 'Stop'
$integration = Join-Path (Split-Path -Parent $PSScriptRoot) 'windows-integration.ps1'
$status = & $integration -Action Status
foreach ($option in 'Installed', 'FolderMenu', 'BackgroundMenu', 'DriveMenu', 'FolderDefault', 'DriveDefault', 'WinE') {
    if (-not $status.$option) { throw "Missing integration: $option." }
}

$originalProfile = $env:LOCALAPPDATA
$fixture = Join-Path ([IO.Path]::GetTempPath()) ("IraFiles smoke " + [guid]::NewGuid())
$folder = Join-Path $fixture ([string][char]0x00F1 + ' folder')
[void][IO.Directory]::CreateDirectory($folder)
$started = @()
try {
    # Keep test windows from writing to the user's saved session.
    $env:LOCALAPPDATA = $fixture
    $cases = @(
        @{ Item = $folder; Verb = ''; Title = (Split-Path -Leaf $folder) },
        @{ Item = $folder; Verb = 'open'; Title = (Split-Path -Leaf $folder) },
        @{ Item = $folder; Verb = 'IraFiles.OpenFolder'; Title = (Split-Path -Leaf $folder) },
        @{ Item = [IO.Path]::GetPathRoot($folder); Verb = 'open'; Title = [IO.Path]::GetPathRoot($folder) },
        @{ Item = 'shell:::{52205fd8-5dfb-447d-801a-d0b52f2e83e1}'; Verb = 'OpenNewWindow'; Title = (Split-Path -Leaf ([Environment]::GetFolderPath('UserProfile'))) }
    )
    if ($NetworkFolder) {
        if ($NetworkFolder -notmatch '^\\\\' -or -not [IO.Directory]::Exists($NetworkFolder)) {
            throw 'NetworkFolder must be an accessible UNC directory.'
        }
        $cases += @{ Item = $NetworkFolder; Verb = 'open'; Title = $null }
    }
    foreach ($case in $cases) {
        $info = [Diagnostics.ProcessStartInfo]::new($case.Item)
        $info.UseShellExecute = $true
        $info.Verb = $case.Verb
        $process = [Diagnostics.Process]::Start($info)
        if ($null -eq $process) { throw "Shell returned no process for '$($case.Verb)'." }
        if ($process.ProcessName -ne 'IraFiles') { throw "Shell started $($process.ProcessName)." }
        $started += $process
        $deadline = [DateTime]::UtcNow.AddSeconds(10)
        do {
            $process.Refresh()
            if ($process.MainWindowTitle) { break }
            if ($process.HasExited) { throw "IraFiles exited with code $($process.ExitCode)." }
            Start-Sleep -Milliseconds 100
        } while ([DateTime]::UtcNow -lt $deadline)
        if (-not $process.MainWindowTitle -or ($case.Title -and $process.MainWindowTitle -ne $case.Title)) {
            throw "Unexpected title '$($process.MainWindowTitle)' for '$($case.Item)'."
        }
        Write-Output "Shell verb '$($case.Verb)' opened '$($process.MainWindowTitle)'."
    }
} finally {
    $env:LOCALAPPDATA = $originalProfile
    foreach ($process in $started) {
        try {
            $process.Refresh()
            if (-not $process.HasExited) {
                if (-not $process.CloseMainWindow() -or -not $process.WaitForExit(3000)) {
                    $process.Kill()
                    $process.WaitForExit()
                }
            }
        } finally { $process.Dispose() }
    }
    $expected = Join-Path ([IO.Path]::GetTempPath()) ([IO.Path]::GetFileName($fixture))
    if ([IO.Path]::GetFullPath($fixture) -cne [IO.Path]::GetFullPath($expected)) {
        throw "Unexpected fixture path '$fixture'."
    }
    Remove-Item -LiteralPath $fixture -Recurse -Force
}

if ($VerifyRollback) {
    # Exercise restoration with values that Windows and other file managers can own.
    $null = . $integration -Action Status
    & {
        $testRoot = 'Software\IraFiles\Tests\' + [guid]::NewGuid()
        $classes = "$testRoot\Classes"
        $journalRoot = "$testRoot\Journal"
        $path = "$classes\Directory\shell"
        $original = '%USERPROFILE%\other.exe'
        try {
            Write-Value $path '' $original 'ExpandString'
            Update-Entry 'Directory\shell' '' 'open' $true
            Update-Entry 'Directory\shell' '' 'open' $true
            Update-Entry 'Directory\shell' '' 'open' $false
            $restored = Read-Value $path ''
            if ($restored.Kind -ne 'ExpandString' -or $restored.Value -cne $original) {
                throw 'Previous registry value or type was lost.'
            }
            Update-Entry 'Directory\shell' '' 'open' $true
            Write-Value $path '' 'third-party'
            Update-Entry 'Directory\shell' '' 'open' $false
            if ((Read-Value $path '').Value -cne 'third-party') { throw 'Newer value was overwritten.' }
            Write-Output 'Rollback preserved an expandable value and a newer external change.'
        } finally { $userRegistry.DeleteSubKeyTree($testRoot, $false) }
    }
    try {
        & $integration -Action RemoveIntegration
        $removed = & $integration -Action Status
        foreach ($option in 'FolderMenu', 'BackgroundMenu', 'DriveMenu', 'FolderDefault', 'DriveDefault', 'WinE') {
            if ($removed.$option) { throw "Integration still active: $option." }
        }
        Write-Output 'All IraFiles entries were removed.'
    } finally {
        & $integration -Action Install
        & $integration -Action EnableDefault
    }
}
