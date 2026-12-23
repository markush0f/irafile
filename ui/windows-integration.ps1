[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('Install', 'EnableDefault', 'DisableDefault', 'RemoveIntegration', 'Status')]
    [string]$Action
)

$ErrorActionPreference = 'Stop'
$userRegistry = [Microsoft.Win32.Registry]::CurrentUser
$classes = 'Software\Classes'
$journalRoot = 'Software\IraFiles\ShellIntegration'
$installDir = Join-Path $env:LOCALAPPDATA 'Programs\IraFiles'
$exe = Join-Path $installDir 'IraFiles.exe'
$openFolder = '"' + $exe + '" "%1\."'
$openHome = '"' + $exe + '" "' + [Environment]::GetFolderPath('UserProfile') + '"'
$menuTitle = 'Abrir en IraFiles'
$shortcut = 'CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\OpenNewWindow\command'

function Read-Value($path, $name) {
    $key = $userRegistry.OpenSubKey($path)
    if ($null -eq $key) { return }
    try {
        if ($key.GetValueNames() -contains $name) {
            [pscustomobject]@{
                Value = $key.GetValue($name, $null, 'DoNotExpandEnvironmentNames')
                Kind = $key.GetValueKind($name)
            }
        }
    } finally { $key.Dispose() }
}

function Write-Value($path, $name, $value, $kind = 'String') {
    $key = $userRegistry.CreateSubKey($path)
    try { $key.SetValue($name, $value, $kind) }
    finally { $key.Dispose() }
}

function Remove-Value($path, $name) {
    $key = $userRegistry.OpenSubKey($path, $true)
    if ($null -eq $key) { return }
    try { $key.DeleteValue($name, $false) }
    finally { $key.Dispose() }
}

function Remove-EmptyKeys($path) {
    # Prune empty verb paths and leave the parent class intact.
    while ($path -match '\\(?:command|open|shell|OpenNewWindow|IraFiles.OpenFolder)$') {
        $key = $userRegistry.OpenSubKey($path)
        if ($null -ne $key) {
            try { $empty = $key.ValueCount -eq 0 -and $key.SubKeyCount -eq 0 }
            finally { $key.Dispose() }
            if (-not $empty) { return }
            $userRegistry.DeleteSubKey($path, $false)
        }
        $path = Split-Path -Parent $path
    }
}

function Update-Entry($relativePath, $name, $desired, [bool]$enable) {
    $path = "$classes\$relativePath"
    $journal = "$journalRoot\$relativePath\$name"
    $applied = Read-Value $journal 'Applied'
    $current = Read-Value $path $name
    if ($enable) {
        if ($null -eq $applied -or $current.Kind -ne 'String' -or
            $current.Value -cne $applied.Value) {
            # Record the original kind and contents before touching the association.
            Remove-Value $journal 'Previous'
            if ($null -ne $current) {
                Write-Value $journal 'Previous' $current.Value $current.Kind
            }
            Write-Value $journal 'Applied' $desired
        } elseif ($applied.Value -cne $desired) {
            throw "Unexpected IraFiles registration in $path ($name)."
        }
        Write-Value $path $name $desired
    } elseif ($null -ne $applied) {
        if ($current.Kind -eq 'String' -and $current.Value -ceq $applied.Value) {
            $previous = Read-Value $journal 'Previous'
            if ($null -eq $previous) {
                Remove-Value $path $name
            } else {
                Write-Value $path $name $previous.Value $previous.Kind
            }
        }
        Remove-Value $journal 'Applied'
        Remove-Value $journal 'Previous'
        Remove-EmptyKeys $path
    }
}

function Set-Menu([bool]$enabled) {
    foreach ($class in 'Directory', 'Directory\Background', 'Drive') {
        $verb = "$class\shell\IraFiles.OpenFolder"
        $command = $openFolder
        if ($class -eq 'Directory\Background') { $command = $command.Replace('%1', '%V') }
        Update-Entry "$verb\command" '' $command $enabled
        Update-Entry $verb 'Icon' $exe $enabled
        Update-Entry $verb '' $menuTitle $enabled
    }
}

function Set-Default([bool]$enabled) {
    foreach ($class in 'Directory', 'Drive') {
        Update-Entry "$class\shell\open\command" 'DelegateExecute' '' $enabled
        Update-Entry "$class\shell\open\command" '' $openFolder $enabled
        Update-Entry "$class\shell" '' 'open' $enabled
    }
    Update-Entry $shortcut 'DelegateExecute' '' $enabled
    Update-Entry $shortcut '' $openHome $enabled
}

function Notify-Shell {
    if (-not ('IraFilesShellChange' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class IraFilesShellChange {
    [DllImport("shell32.dll")]
    public static extern void SHChangeNotify(int id, uint flags, IntPtr first, IntPtr second);
}
'@
    }
    [IraFilesShellChange]::SHChangeNotify(0x08000000, 0, [IntPtr]::Zero, [IntPtr]::Zero)
}

$sid = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$lock = [Threading.Mutex]::new($false, "Global\IraFiles.ShellIntegration.$sid")
$locked = $false
try {
    try { $locked = $lock.WaitOne(0) }
    catch [Threading.AbandonedMutexException] { $locked = $true }
    if (-not $locked) { throw 'Another IraFiles integration command is running.' }
    switch ($Action) {
        'Install' {
            $source = Join-Path $PSScriptRoot 'target\release\irafiles-ui.exe'
            if (-not [IO.File]::Exists($source)) { throw 'Run ui\build.ps1 first.' }
            [void][IO.Directory]::CreateDirectory($installDir)
            $staged = Join-Path $installDir ("IraFiles-" + [guid]::NewGuid() + ".tmp")
            try {
                [IO.File]::Copy($source, $staged)
                if ([IO.File]::Exists($exe)) {
                    [IO.File]::Replace($staged, $exe, [NullString]::Value)
                } else {
                    [IO.File]::Move($staged, $exe)
                }
            } finally { [IO.File]::Delete($staged) }
            Set-Menu $true
        }
        'EnableDefault' {
            if (-not [IO.File]::Exists($exe)) { throw 'Run this script with Install first.' }
            try { Set-Default $true }
            catch { Set-Default $false; throw }
        }
        'DisableDefault' { Set-Default $false }
        'RemoveIntegration' {
            Set-Default $false
            Set-Menu $false
        }
        'Status' {
            [pscustomobject]@{
                Executable = $exe
                Installed = [IO.File]::Exists($exe)
                FolderMenu = (Read-Value "$classes\Directory\shell\IraFiles.OpenFolder\command" '').Value -ceq $openFolder
                BackgroundMenu = (Read-Value "$classes\Directory\Background\shell\IraFiles.OpenFolder\command" '').Value -ceq $openFolder.Replace('%1', '%V')
                DriveMenu = (Read-Value "$classes\Drive\shell\IraFiles.OpenFolder\command" '').Value -ceq $openFolder
                FolderDefault = (Read-Value "$classes\Directory\shell\open\command" '').Value -ceq $openFolder -and (Read-Value "$classes\Directory\shell" '').Value -eq 'open'
                DriveDefault = (Read-Value "$classes\Drive\shell\open\command" '').Value -ceq $openFolder -and (Read-Value "$classes\Drive\shell" '').Value -eq 'open'
                WinE = (Read-Value "$classes\$shortcut" '').Value -ceq $openHome
            }
        }
    }
} finally {
    if ($locked) {
        $lock.ReleaseMutex()
        if ($Action -ne 'Status') { Notify-Shell }
    }
    $lock.Dispose()
}
