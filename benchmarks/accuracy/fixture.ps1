#requires -Version 5.1
<#
  Fixture v1. Run as the same Windows user from a 64-bit PowerShell.
    .\fixture.ps1 create
    .\fixture.ps1 verify
    .\fixture.ps1 score -Exe C:\build\Unlatch.exe
    .\fixture.ps1 cleanup
  Use a disposable test account. No installation, registration or removal of
  applications. The two scan commands only read inventory and matching paths.
  The nonce lives beside the test folders, outside this repository. If any
  check fails, inspect the fixture manually. There is no force option.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory, Position = 0)]
    [ValidateSet('create','verify','score','cleanup')]
    [string]$Action,
    [string]$Exe
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$name = 'ZefiraCanvas090'
$near = 'ZefiraCanvas090Plus'
$prefix = 'Unlatch-accuracy-v1'
$stage = 'Windows profile validation'

function Assert-Condition([bool]$Valid) {
    if (-not $Valid) { throw 'Fixture check failed.' }
}

function Assert-LocalDirectory([string]$Path) {
    Assert-Condition ($Path -match '^[A-Za-z]:\\' -and [IO.Path]::GetFullPath($Path) -ceq $Path)
    $drive = [IO.DriveInfo]::new([IO.Path]::GetPathRoot($Path))
    Assert-Condition ($drive.DriveType -eq 'Fixed' -and $drive.DriveFormat -eq 'NTFS')
    for ($dir = [IO.DirectoryInfo]::new($Path); $null -ne $dir; $dir = $dir.Parent) {
        $attrs = [IO.File]::GetAttributes($dir.FullName)
        Assert-Condition (($attrs -band 0x410) -eq 0x10) # Directory, never a reparse point.
    }
}

function Assert-PlainFile([string]$Path) {
    Assert-LocalDirectory ([IO.Path]::GetDirectoryName($Path))
    $item = Get-Item -Force -LiteralPath $Path
    Assert-Condition (-not $item.PSIsContainer -and -not $item.LinkType -and ($item.Attributes -band 0x407) -eq 0)
    $streams = @(Get-Item -Force -LiteralPath $Path -Stream '*')
    Assert-Condition ($streams.Count -eq 1 -and $streams[0].Stream -ceq ':$DATA' -and $item.Length -le 128)
}

function Write-NewFile([string]$Path, [string]$Text) {
    Assert-LocalDirectory ([IO.Path]::GetDirectoryName($Path))
    $stream = [IO.File]::Open($Path, 'CreateNew', 'Write', 'None')
    try {
        $bytes = [Text.Encoding]::ASCII.GetBytes($Text)
        $stream.Write($bytes, 0, $bytes.Length)
        $stream.Flush($true)
    } finally { $stream.Dispose() }
}

function Read-FixtureFile([string]$Path) {
    Assert-PlainFile $Path
    return [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($Path))
}

function Test-FixtureKey([string]$Leaf, [string]$Nonce) {
    $key = [UnlatchAccuracyV1]::Open($software.Handle, $Leaf, $false)
    try {
        Assert-Condition ($key.SubKeyCount -eq 0 -and $key.ValueCount -eq 1)
        Assert-Condition ($key.GetValueNames()[0] -ceq 'Fixture' -and $key.GetValueKind('Fixture') -eq 'String')
        Assert-Condition ($key.GetValue('Fixture') -ceq "$prefix/$Nonce/$Leaf")
    } finally { $key.Dispose() }
}

function Assert-Fixture([string]$Nonce) {
    Assert-Condition ((Read-FixtureFile $marker) -ceq "$prefix/$Nonce")
    foreach ($path in $folders.Keys) {
        Assert-LocalDirectory $path
        $entries = [IO.Directory]::GetFileSystemEntries($path)
        Assert-Condition ($entries.Length -eq $folders[$path].Count)
        foreach ($entry in $entries) {
            Assert-Condition ($folders[$path] -ccontains [IO.Path]::GetFileName($entry))
        }
    }
    foreach ($path in $files.Keys) {
        Assert-Condition ((Read-FixtureFile $path) -ceq "$prefix/$Nonce/$($files[$path])")
    }
    foreach ($leaf in $name, $near) { Test-FixtureKey $leaf $Nonce }
}

function Assert-Absent {
    foreach ($path in $marker, $localExact, $roamExact, $localNear, $roamNear) {
        $parent = [IO.Path]::GetDirectoryName($path)
        Assert-LocalDirectory $parent
        Assert-Condition ([IO.Directory]::GetFileSystemEntries($parent, [IO.Path]::GetFileName($path)).Length -eq 0)
    }
    $keys = $software.GetSubKeyNames()
    Assert-Condition ($keys -notcontains $name -and $keys -notcontains $near)
}

function Invoke-ReadOnlyScan([string]$Mode) {
    $info = [Diagnostics.ProcessStartInfo]::new()
    $info.FileName = $binary
    $info.Arguments = "$Mode $name"
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.StandardOutputEncoding = [Text.Encoding]::UTF8
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stderr = $process.StandardError.ReadToEndAsync()
        $stdout = $process.StandardOutput.ReadToEnd()
        $process.WaitForExit()
        Assert-Condition ($process.ExitCode -eq 0 -and $stderr.Result.Length -eq 0)
        return ($stdout | ConvertFrom-Json)
    } finally { $process.Dispose() }
}

function Measure-Scan([string[]]$Paths, [bool]$Deep) {
    $exact = @($localExact, $roamExact, "HKCU\Software\$name")
    $decoys = @($localNear, $roamNear, "HKCU\Software\$near")
    $expected = $exact + $decoys
    if ($Deep) { $expected += "$localExact\Cache" }
    return [ordered]@{
        exact_hits = @($exact | Where-Object { $Paths -contains $_ }).Count
        decoy_hits = @($decoys | Where-Object { $Paths -contains $_ }).Count
        extra_rows = @($Paths | Where-Object { $expected -notcontains $_ }).Count
        duplicate_rows = $Paths.Count - @($Paths | Sort-Object -Unique).Count
    }
}

try {
    Assert-Condition ([Environment]::OSVersion.Platform -eq 'Win32NT' -and [Environment]::Is64BitProcess)
    $profileDir = [Environment]::GetFolderPath('UserProfile', 'DoNotVerify')
    $local = [Environment]::GetFolderPath('LocalApplicationData', 'DoNotVerify')
    $roaming = [Environment]::GetFolderPath('ApplicationData', 'DoNotVerify')
    Assert-Condition ($profileDir.Length -gt 3 -and $local -eq "$profileDir\AppData\Local" -and $roaming -eq "$profileDir\AppData\Roaming")
    Assert-LocalDirectory $local
    Assert-LocalDirectory $roaming
    $marker = "$local\$prefix.marker"
    $localExact = "$local\$name"
    $roamExact = "$roaming\$name"
    $localNear = "$local\$near"
    $roamNear = "$roaming\$near"
    $folders = [ordered]@{
        $localExact = @('Cache','Saves')
        "$localExact\Cache" = @('tile.bin')
        "$localExact\Saves" = @('level.sav')
        $roamExact = @('prefs.js')
        $localNear = @('data.bin')
        $roamNear = @('data.bin')
    }
    $files = [ordered]@{
        "$localExact\Cache\tile.bin" = 'tile'
        "$localExact\Saves\level.sav" = 'save'
        "$roamExact\prefs.js" = 'prefs'
        "$localNear\data.bin" = 'decoy-local'
        "$roamNear\data.bin" = 'decoy-roaming'
    }

    # Exclusive directory creation and registry key disposition avoid adopting
    # an existing empty folder/key. Open registry links themselves, not targets.
    $stage = 'Windows fixture helpers'
    if (-not ('UnlatchAccuracyV1' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32;
using Microsoft.Win32.SafeHandles;
public static class UnlatchAccuracyV1 {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode)]
    static extern bool CreateDirectory(string path, IntPtr security);
    [DllImport("advapi32.dll", CharSet=CharSet.Unicode)]
    static extern int RegCreateKeyEx(SafeRegistryHandle parent, string name, int reserved,
        string type, int opts, int rights, IntPtr security, out SafeRegistryHandle key, out int disposition);
    [DllImport("advapi32.dll", CharSet=CharSet.Unicode)]
    static extern int RegOpenKeyEx(SafeRegistryHandle parent, string name, int opts,
        int rights, out SafeRegistryHandle key);
    public static void MakeDirectory(string path) {
        if (!CreateDirectory(path, IntPtr.Zero)) throw new InvalidOperationException();
    }
    public static RegistryKey Open(SafeRegistryHandle parent, string name, bool create) {
        SafeRegistryHandle key;
        int disposition = 0;
        int error = create
            ? RegCreateKeyEx(parent, name, 0, null, 0, 0x2001f, IntPtr.Zero, out key, out disposition)
            : RegOpenKeyEx(parent, name, 8, 0x20019, out key);
        if (error != 0 || (create && disposition != 1)) {
            if (key != null) key.Dispose();
            throw new InvalidOperationException();
        }
        return RegistryKey.FromHandle(key);
    }
}
'@
    }
    $software = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software', ($Action -in 'create','cleanup'))
    try {
        if ($Action -eq 'create') {
            $stage = 'collision preflight'
            Assert-Absent
            $stage = 'exclusive creation'
            $nonce = [Guid]::NewGuid().ToString('N')
            Write-NewFile $marker "$prefix/$nonce"
            foreach ($path in $folders.Keys) {
                Assert-LocalDirectory ([IO.Path]::GetDirectoryName($path))
                [UnlatchAccuracyV1]::MakeDirectory($path)
            }
            foreach ($path in $files.Keys) { Write-NewFile $path "$prefix/$nonce/$($files[$path])" }
            foreach ($leaf in $name, $near) {
                $key = [UnlatchAccuracyV1]::Open($software.Handle, $leaf, $true)
                try { $key.SetValue('Fixture', "$prefix/$nonce/$leaf", 'String') }
                finally { $key.Dispose() }
            }
        } else {
            $stage = 'ownership marker'
            $token = Read-FixtureFile $marker
            Assert-Condition ($token -cmatch "\A$prefix/[0-9a-f]{32}\z")
            $nonce = $token.Split('/')[1]
        }
        $stage = 'fixture shape and ownership'
        Assert-Fixture $nonce
        $summary = [ordered]@{ fixture = 1; action = $Action; exact_targets = 3; decoys = 3 }
        if ($Action -eq 'score') {
            $stage = 'executable validation'
            $binary = (Get-Item -LiteralPath $Exe).FullName
            Assert-LocalDirectory ([IO.Path]::GetDirectoryName($binary))
            Assert-Condition ([IO.Path]::GetFileName($binary) -eq 'Unlatch.exe' -and ([IO.File]::GetAttributes($binary) -band 0x410) -eq 0)
            $stage = 'standard scan'
            $standard = Invoke-ReadOnlyScan '--scan'
            $summary.standard = Measure-Scan (@($standard.folders) + @($standard.registry)) $false
            $summary.standard.warnings = @($standard.warnings).Count
            $summary.standard.review_only = $null -ne $standard.review_only
            $stage = 'deep scan'
            $deep = Invoke-ReadOnlyScan '--deep-scan'
            $rows = @($deep.rows)
            $summary.deep = Measure-Scan @($rows | ForEach-Object { $_.path }) $true
            $summary.deep.skipped = $deep.skipped
            $summary.deep.incomplete = $deep.incomplete
            $summary.deep.eligible_cache = @($rows | Where-Object { $_.path -eq "$localExact\Cache" -and $_.eligible_cache }).Count
            $summary.deep.unexpected_eligible = @($rows | Where-Object { $_.path -ne "$localExact\Cache" -and $_.eligible_cache }).Count
            $summary.deep.personal_folders = @($rows | Where-Object { $_.path -in $localExact,$roamExact -and $_.personal }).Count
            $stage = 'post-scan verification'
            Assert-Fixture $nonce
        }
        if ($Action -eq 'cleanup') {
            $stage = 'non-recursive cleanup'
            foreach ($path in $files.Keys) {
                Assert-Condition ((Read-FixtureFile $path) -ceq "$prefix/$nonce/$($files[$path])")
                [IO.File]::Delete($path)
            }
            $reverse = @($folders.Keys)
            [Array]::Reverse($reverse)
            foreach ($path in $reverse) {
                Assert-LocalDirectory $path
                [IO.Directory]::Delete($path, $false)
            }
            foreach ($leaf in $name, $near) {
                Test-FixtureKey $leaf $nonce
                $software.DeleteSubKey($leaf, $true)
            }
            Assert-Condition ((Read-FixtureFile $marker) -ceq "$prefix/$nonce")
            [IO.File]::Delete($marker)
            Assert-Absent
        }
        $summary | ConvertTo-Json -Depth 4 -Compress
    } finally { $software.Dispose() }
} catch {
    [Console]::Error.WriteLine("Accuracy fixture stopped during $stage. No automatic retries. Inspect any existing fixture before continuing.")
    exit 1
}
