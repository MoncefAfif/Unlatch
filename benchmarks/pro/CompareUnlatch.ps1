# Run on Windows from a non-elevated PowerShell session with both releases closed.
param(
    [Parameter(Mandatory=$true)][string]$PreviousExe,
    [Parameter(Mandatory=$true)][string]$CurrentExe
)
$ErrorActionPreference = 'Stop'
$paths = @{
    '0.11.1' = (Resolve-Path -LiteralPath $PreviousExe).Path
    '0.11.2' = (Resolve-Path -LiteralPath $CurrentExe).Path
}
$expected = @{
    '0.11.1' = '0363ce508184f14ec1addd451716cb9e414fca3759770831e124ab3069d73b4f'
    '0.11.2' = '08094b7e019f0cf702a4e8f6f7433265b07f7b2762ddb7c6b2462524d3fad014'
}
foreach ($version in $paths.Keys) {
    $algorithm = [Security.Cryptography.SHA256]::Create()
    try {
        $hash = $algorithm.ComputeHash([IO.File]::ReadAllBytes($paths[$version]))
        if ([BitConverter]::ToString($hash).Replace('-', '') -ne $expected[$version]) {
            throw "Unexpected v$version executable"
        }
    } finally { $algorithm.Dispose() }
}
if (Get-Process -Name Unlatch,RevoUninPro -ErrorAction SilentlyContinue) {
    throw 'Close both applications before starting the comparison.'
}

# One warm-up each, then six alternating pairs. Only close the process we started.
foreach ($pair in 0..6) {
    $versions = @('0.11.1', '0.11.2')
    if ($pair % 2 -eq 0) { [array]::Reverse($versions) }
    $order = 0
    foreach ($version in $versions) {
        $order++
        $path = $paths[$version]
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $app = Start-Process -FilePath $path -WorkingDirectory (Split-Path -Parent $path) -WindowStyle Hidden -PassThru
        try {
            while ($clock.ElapsedMilliseconds -lt 5000) {
                Start-Sleep -Milliseconds ([Math]::Max(1, 5000 - [int]$clock.ElapsedMilliseconds))
            }
            $app.Refresh()
            $resident = $app.WorkingSet64
            $private = $app.PrivateMemorySize64
            $elapsed = [Math]::Round($clock.Elapsed.TotalMilliseconds, 3)
            if ($elapsed -gt 5300 -or $app.MainWindowTitle -ne 'Unlatch' -or !$app.Responding) {
                throw "Invalid sample for v$version in pair $pair"
            }
            [PSCustomObject]@{
                pair = $pair
                launch_order = $order
                version = $version
                elapsed_ms = $elapsed.ToString([Globalization.CultureInfo]::InvariantCulture)
                working_set_bytes = $resident
                private_commit_bytes = $private
            }
        } finally {
            if (!$app.HasExited) {
                if (!$app.CloseMainWindow() -or !$app.WaitForExit(10000)) {
                    throw "Could not close v$version normally"
                }
            }
            $app.Dispose()
        }
        Start-Sleep -Milliseconds 420
    }
}
