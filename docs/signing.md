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

## Automatic updates

Ordinary builds have no trusted update certificate configured. They support optional release checks and manual downloads. To enable automatic installation for a future signed build, set the build environment variable `UNLATCH_UPDATE_CERT_SHA256` to the 64 hexadecimal characters of the SHA-256 digest of the DER-encoded signing certificate. This differs from the 40-character store thumbprint used by SignTool. Verify the certificate and its provenance independently. Build the release, sign it and verify the final executable and its version metadata.

Users must opt in to both startup checks and automatic installation. The updater checks a newer stable GitHub release, a unique asset named `Unlatch.exe` of at most 32 MiB, the GitHub SHA-256 digest, Windows Authenticode trust, the pinned certificate on both copies, product identity and version. Certificate changes require a manual upgrade. WinGet-managed installations should use WinGet.

Test the actual signed transition in a disposable Windows VM before distributing a pinned build. Include untrusted and expired signers, key rotation, wrong versions, truncated downloads, occupied destinations and insufficient permissions. No trusted signing certificate was available for the 0.8.0 release.

The update runs without automatic elevation. It keeps the old executable beside the new file with a versioned `.previous` suffix. Reopen Unlatch to use the new version. If interrupted between renames, verify the previous file against the original release checksum before restoring it to the empty `Unlatch.exe` path. Do not launch a pending file.
