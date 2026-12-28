#requires -Version 5.1
<#
.SYNOPSIS
Sign a staged, unsigned Unlatch.exe with a specific current-user certificate.
.DESCRIPTION
Run this optional step before computing release checksums or building archives.
See docs/signing.md for prerequisites. No private key file is read or exported.
#>
[CmdletBinding(SupportsShouldProcess)]
param(
    [Parameter(Mandatory)]
    [ValidateNotNullOrEmpty()]
    [string]$Path,

    [Parameter(Mandatory)]
    [ValidatePattern('^[0-9a-fA-F]{40}$')]
    [string]$Thumbprint,

    [uri]$TimestampUrl = 'http://timestamp.digicert.com'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

if (-not $TimestampUrl.IsAbsoluteUri -or $TimestampUrl.Scheme -notin 'http', 'https' -or
    -not $TimestampUrl.Host -or $TimestampUrl.UserInfo) {
    throw 'Specify an HTTP or HTTPS RFC 3161 timestamp endpoint without credentials.'
}

$file = Get-Item -LiteralPath $Path
if ($file -isnot [System.IO.FileInfo] -or $file.Name -ne 'Unlatch.exe' -or
    $file.FullName -notmatch '^[a-zA-Z]:\\' -or $file.PSDrive.DisplayRoot) {
    throw 'Specify a local staged Unlatch.exe file.'
}
for ($item = $file; $null -ne $item; $item = $parent) {
    if ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
        throw 'Stage the executable in an ordinary directory without links or junctions.'
    }
    $parent = if ($item -is [System.IO.FileInfo]) { $item.Directory } else { $item.Parent }
}
if (-not $PSCmdlet.ShouldProcess($file.FullName, "Sign with $Thumbprint and timestamp using $TimestampUrl")) {
    return
}

# Restrict discovery to the Windows SDK installation, never the working directory.
$kits = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits\10\bin'
$tool = Get-ChildItem -LiteralPath $kits -Directory |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
    Sort-Object { [version]$_.Name } -Descending |
    ForEach-Object { Join-Path $_.FullName 'x64\signtool.exe' } |
    Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
    Select-Object -First 1
if (-not $tool) {
    throw 'Install the x64 Windows SDK signing tools.'
}
$certificate = Get-ChildItem -Path Cert:\CurrentUser\My -CodeSigningCert |
    Where-Object { $_.Thumbprint -eq $Thumbprint }
$now = Get-Date
if (-not $certificate -or -not $certificate.HasPrivateKey -or
    $certificate.NotBefore -gt $now -or $certificate.NotAfter -lt $now) {
    throw 'A current code-signing certificate with a private key is required in Cert:\CurrentUser\My.'
}

# Work on a new sibling so a signing, timestamp or verification failure preserves the input.
$inputHash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
$temporary = Join-Path $file.DirectoryName ("Unlatch-sign-" + [guid]::NewGuid().ToString('N') + '.exe')
[System.IO.File]::Copy($file.FullName, $temporary, $false)
try {
    if ((Get-FileHash -LiteralPath $temporary -Algorithm SHA256).Hash -ne $inputHash -or
        (Get-AuthenticodeSignature -LiteralPath $temporary).Status -ne 'NotSigned') {
        throw 'Expected an unchanged, unsigned build.'
    }

    & $tool sign /s My /sha1 $Thumbprint /fd SHA256 /tr $TimestampUrl.AbsoluteUri /td SHA256 $temporary
    if ($LASTEXITCODE -ne 0) { throw "Signing or timestamping failed ($LASTEXITCODE)." }
    & $tool verify /pa /tw $temporary
    if ($LASTEXITCODE -ne 0) { throw "Authenticode verification failed ($LASTEXITCODE)." }

    $signature = Get-AuthenticodeSignature -LiteralPath $temporary
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $Thumbprint -or
        -not $signature.TimeStamperCertificate) {
        throw 'Expected a trusted, timestamped Authenticode signature from the selected certificate.'
    }
    if ((Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -ne $inputHash) {
        throw 'The staged build changed while signing. Stage a fresh build and try again.'
    }
    # Windows PowerShell turns $null into a zero-length backup path here.
    [System.IO.File]::Replace($temporary, $file.FullName, [NullString]::Value)
} finally {
    if ([System.IO.File]::Exists($temporary)) { Remove-Item -LiteralPath $temporary -Force }
}

Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256
