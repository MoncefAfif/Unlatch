# Optional signing for a Windows release

Use this step only when you have a trusted code-signing certificate and access to its private key. It runs manually on Windows. The normal Cargo build and release process do not sign an executable.

## Prerequisites

- Use a trusted Windows machine with PowerShell 5.1 or later and the x64 [SignTool from the Windows SDK](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool).
- Install your code-signing certificate in the current user’s Personal certificate store. Keep the key in its existing provider or hardware token. Never put passwords or private keys in Git, command-line arguments, or release files.
- Build and test the intended source revision. Place a fresh unsigned copy of `Unlatch.exe` in a private local staging folder without junctions or symlinks. Keep the original build separately. Check the path and provenance yourself before signing.

## Select the certificate and inspect the operation

Run these commands in PowerShell from the repository root. Check the certificate subject, expiration date and thumbprint against your issuer’s records.

```powershell
Get-ChildItem -Path Cert:\CurrentUser\My -CodeSigningCert |
    Select-Object Subject, NotAfter, HasPrivateKey, Thumbprint

$thumbprint = Read-Host 'Enter the selected 40-character certificate thumbprint'
$staged = '.\staging\Unlatch.exe'
.\scripts\sign-release.ps1 -Path $staged -Thumbprint $thumbprint -WhatIf
```

`-WhatIf` checks the arguments and target path only. It stops before loading the certificate, contacting the timestamp service or writing files.

## Sign and verify

The script uses the RFC 3161 endpoint `http://timestamp.digicert.com` shown in [Microsoft’s SignTool examples](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool#examples). Supply `-TimestampUrl` on both invocations if your issuer requires another endpoint. Timestamping sends a digest of the signature to that service.

```powershell
.\scripts\sign-release.ps1 -Path $staged -Thumbprint $thumbprint
Get-AuthenticodeSignature -LiteralPath $staged |
    Format-List Status, SignerCertificate, TimeStamperCertificate
Get-FileHash -LiteralPath $staged -Algorithm SHA256
```

SignTool selects the certificate by its thumbprint. Both the file signature and the timestamp use SHA-256. The script signs a temporary sibling and verifies it using SignTool and [Get-AuthenticodeSignature](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.security/get-authenticodesignature). It replaces the staged file only after checking the signature, signer, timestamp and original input hash.

Stop on any warning or failure. A successful run should show `Valid`, the chosen signer and a timestamp certificate. Test the signed executable before creating archives, computing final checksums, uploading a release, scanning with VirusTotal or submitting manifests to WinGet. Signing changes the executable’s hash. Leave already published release files untouched.
