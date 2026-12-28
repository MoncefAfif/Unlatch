//! Unattended replacement requires opt-in, a release build with a pinned signer,
//! two trusted Authenticode signatures and the public release asset digest.
use crate::{
    cleanup,
    windows_tools::{paths, windows},
};
use sha2::{Digest, Sha256};
use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::Path,
};
pub const PIN: Option<&str> = option_env!("UNLATCH_UPDATE_CERT_SHA256");
fn digest_ok(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn supported() -> bool {
    PIN.is_some_and(digest_ok) && !cfg!(any(debug_assertions, feature = "preview"))
}
use serde::Deserialize;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::{Win32::Networking::WinHttp::*, core::w};

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: each live handle was returned by WinHTTP and has one owner.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn success(ok: i32) -> Result<(), String> {
    if ok == 0 {
        Err(std::io::Error::last_os_error().to_string())
    } else {
        Ok(())
    }
}
fn handle(p: *mut c_void) -> Result<Handle, String> {
    success(i32::from(!p.is_null()))?;
    Ok(Handle(p))
}
fn fetch(asset: Option<&str>) -> Result<Vec<u8>, String> {
    let path: Vec<u16> = asset
        .map_or_else(
            || "/repos/MoncefAfif/Unlatch/releases/latest".into(),
            |tag| format!("/MoncefAfif/Unlatch/releases/download/{tag}/Unlatch.exe"),
        )
        .encode_utf16()
        .chain([0])
        .collect();
    let limit = if asset.is_some() {
        32 * 1024 * 1024
    } else {
        512 * 1024
    };
    // SAFETY: these are synchronous WinHTTP calls. All Windows strings are
    // terminated, handles outlive children, and buffer lengths are in bytes.
    unsafe {
        let session = handle(WinHttpOpen(
            w!("Unlatch"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        success(WinHttpSetTimeouts(session.0, 4000, 5000, 5000, 8000))?;
        let conn = handle(WinHttpConnect(
            session.0,
            if asset.is_some() {
                w!("github.com")
            } else {
                w!("api.github.com")
            },
            443,
            0,
        ))?;
        let req = handle(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let policy = if asset.is_some() {
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
        } else {
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER
        };
        success(WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&raw const policy).cast(),
            4,
        ))?;
        success(WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0))?;
        success(WinHttpReceiveResponse(req.0, null_mut()))?;
        let mut status = 0u32;
        let mut len = 4;
        success(WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut len,
            null_mut(),
        ))?;
        if status != 200 {
            return Err(format!("GitHub returned HTTP {status}."));
        }
        let mut data = vec![];
        let mut buf = [0u8; 8192];
        loop {
            let mut n = 0;
            success(WinHttpReadData(
                req.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut n,
            ))?;
            if n == 0 {
                break;
            }
            if data.len() + n as usize > limit {
                return Err("Release response exceeds the size limit.".into());
            }
            data.extend_from_slice(&buf[..n as usize]);
        }
        Ok(data)
    }
}
fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.strip_prefix('v').unwrap_or(s).split('.');
    let mut v = [0; 3];
    for part in &mut v {
        let p = parts.next()?;
        if !p.bytes().all(|c| c.is_ascii_digit()) || (p.len() > 1 && p.starts_with('0')) {
            return None;
        }
        *part = p.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}
#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
}
fn parse(data: &[u8]) -> Result<Option<String>, String> {
    let r: Release = serde_json::from_slice(data).map_err(|_| "Invalid GitHub response.")?;
    if r.prerelease || r.draft {
        return Err("Expected a public stable release.".into());
    }
    let v = version(&r.tag_name).ok_or("Unrecognized release version.")?;
    let current = version(env!("CARGO_PKG_VERSION")).ok_or("Unknown local version.")?;
    Ok((v > current).then_some(r.tag_name))
}
#[derive(Deserialize)]
struct Assets {
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
    size: u64,
}
fn expected(data: &[u8]) -> Result<(String, u64), String> {
    let assets: Assets = serde_json::from_slice(data).map_err(|_| "No release assets.")?;
    let mut list = assets.assets.iter().filter(|e| e.name == "Unlatch.exe");
    let file = list.next().ok_or("Missing Windows release.")?;
    if list.next().is_some() || !(1..=32 * 1024 * 1024).contains(&file.size) {
        return Err("Unexpected release assets.".into());
    }
    let hash = file
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| digest_ok(s))
        .ok_or("Missing release digest.")?;
    Ok((hash.to_ascii_lowercase(), file.size))
}
fn verify(path: &Path, release: &str, pin: &str) -> Result<String, String> {
    let mut file = cleanup::read_only_handle(path).map_err(|e| e.to_string())?;
    let actual = windows::run(
        r#"
$path=$env:UNLATCH_TARGET
$s=Get-AuthenticodeSignature -LiteralPath $path
$v=[Diagnostics.FileVersionInfo]::GetVersionInfo($path)
if ($s.Status -ne 'Valid' -or $s.SignatureType -ne 'Authenticode' -or
    $v.ProductName -cne 'Unlatch' -or $v.OriginalFilename -cne 'Unlatch.exe' -or
    $v.ProductVersion -cne $env:UNLATCH_FAMILY -or $v.FileVersion -cne $env:UNLATCH_FAMILY) {throw 'Untrusted signature or unexpected version.'}
[BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($s.SignerCertificate.RawData)).Replace('-','')
"#,
        path.to_str().ok_or("Invalid update path.")?,
        release,
    )?;
    if !digest_ok(pin) || !actual.eq_ignore_ascii_case(pin) {
        return Err("Unrecognized signing certificate.".into());
    }
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", hash.finalize()))
}
fn checked_file(path: &Path, digest: &str) -> io::Result<std::fs::File> {
    let mut file = cleanup::deletion_handle(path, false, true)?;
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    if format!("{:x}", hash.finalize()) != digest {
        return Err(io::Error::other("Update file changed."));
    }
    Ok(file)
}
fn replace(
    current: &Path,
    temp: &Path,
    backup: &Path,
    old_hash: &str,
    new_hash: &str,
) -> Result<(), String> {
    let old = checked_file(current, old_hash).map_err(|e| e.to_string())?;
    let next = checked_file(temp, new_hash).map_err(|e| e.to_string())?;
    cleanup::rename_handle(&old, backup, false).map_err(|e| e.to_string())?;
    if let Err(e) = cleanup::rename_handle(&next, current, false) {
        cleanup::rename_handle(&old, current, false)
            .map_err(|_| format!("Restore the previous version from {}", backup.display()))?;
        return Err(e.to_string());
    }
    Ok(())
}
fn install(tag: &str, data: &[u8]) -> Result<(), String> {
    if !supported() {
        return Err("This build only supports manual updates.".into());
    }
    let pin = PIN.ok_or("Missing release certificate.")?;
    let new_version = tag.strip_prefix('v').ok_or("Expected versioned release.")?;
    if parse(data)?.as_deref() != Some(tag) {
        return Err("Version mismatch.".into());
    }
    let (digest, size) = expected(data)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    paths::check_drive(&exe).map_err(|e| e.to_string())?;
    if !exe
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("Unlatch.exe"))
        || exe
            .to_string_lossy()
            .to_ascii_lowercase()
            .contains(r"\winget\packages\")
    {
        return Err("Update this copy manually through its installation source.".into());
    }
    let parent = exe.parent().ok_or("Missing installation folder.")?;
    let _guards = cleanup::guard_path(parent).map_err(|e| e.to_string())?;
    let old_version = env!("CARGO_PKG_VERSION");
    let backup = parent.join(format!("Unlatch-{old_version}.previous"));
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let temp = parent.join(format!("Unlatch-{new_version}-{unique}.pending.exe"));
    let old_hash = verify(&exe, old_version, pin)?;
    let bytes = fetch(Some(tag))?;
    if bytes.len() as u64 != size || format!("{:x}", Sha256::digest(&bytes)) != digest {
        return Err("Release digest mismatch.".into());
    }
    let mut output = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    output
        .write_all(&bytes)
        .and_then(|_| output.sync_all())
        .map_err(|e| e.to_string())?;
    drop(output);
    let result = verify(&temp, new_version, pin).and_then(|signed| {
        if signed != digest {
            return Err("Signature and digest refer to different bytes.".into());
        }
        replace(&exe, &temp, &backup, &old_hash, &digest)
    });
    if result.is_err()
        && let Ok(file) = checked_file(&temp, &digest)
    {
        let _ = cleanup::delete_open(file);
    }
    result
}
pub(crate) fn check(auto: bool) -> Result<Option<String>, String> {
    let data = fetch(None)?;
    let tag = parse(&data)?;
    if auto && let Some(t) = &tag {
        install(t, &data)?;
    }
    Ok(tag)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "live GitHub lookup requires UNLATCH_TEST_GITHUB=1"]
    fn github_live_check() {
        if std::env::var("UNLATCH_TEST_GITHUB").as_deref() == Ok("1") {
            check(false).expect("public release check");
        }
    }
    #[test]
    fn rejects_missing_duplicate_and_untrusted_assets() {
        let row = serde_json::json!({"name":"Unlatch.exe","size":42,"digest":format!("sha256:{}","af".repeat(32))});
        let assets = |list: Vec<serde_json::Value>| {
            serde_json::to_vec(&serde_json::json!({"assets":list})).unwrap()
        };
        assert_eq!(expected(&assets(vec![row.clone()])).unwrap().1, 42);
        assert!(expected(&assets(vec![row.clone(), row])).is_err());
        assert!(expected(&assets(vec![])).is_err());
        assert!(!digest_ok(&"x".repeat(64)));
        if !supported() {
            assert!(install("v9.9.9", b"").is_err());
        }
    }
    #[test]
    fn update_preserves_previous_and_rejects_changed_input() {
        let dir = std::env::temp_dir().join(format!(
            "unlatch-swap-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let old = dir.join("old");
        let new = dir.join("new");
        let backup = dir.join("backup");
        let digest = |s: &str| format!("{:x}", Sha256::digest(s.as_bytes()));
        std::fs::write(&old, "first").unwrap();
        std::fs::write(&new, "second").unwrap();
        assert!(replace(&old, &new, &backup, &digest("first"), &digest("changed")).is_err());
        assert_eq!(std::fs::read(&old).unwrap(), b"first");
        replace(&old, &new, &backup, &digest("first"), &digest("second")).unwrap();
        assert_eq!(std::fs::read(&old).unwrap(), b"second");
        assert_eq!(std::fs::read(&backup).unwrap(), b"first");
        std::fs::remove_file(old).unwrap();
        std::fs::remove_file(backup).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn numeric_versions_only() {
        assert!(version("v0.10.0") > version("0.9.999"));
        for bad in [
            "v1.2",
            "1.02.3",
            "v2.1.0-beta",
            "1.0.0.0",
            "1.1.+1",
            "https://untrusted",
        ] {
            assert!(version(bad).is_none());
        }
        assert!(parse(br#"{"tag_name":"v1.0.0","prerelease":true,"draft":false}"#).is_err());
        assert!(
            parse(br#"{"tag_name":"v0.0.1","prerelease":false,"draft":false}"#)
                .unwrap()
                .is_none()
        );
        assert_eq!(
            parse(
                br#"{"tag_name":"v999.2.1","prerelease":false,"draft":false,"html_url":"ignore"}"#
            )
            .unwrap()
            .as_deref(),
            Some("v999.2.1")
        );
    }
}
