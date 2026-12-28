//! User-initiated or opt-in HTTPS lookup. No executable downloads, telemetry or remote URLs.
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
fn fetch() -> Result<Vec<u8>, String> {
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
        let conn = handle(WinHttpConnect(session.0, w!("api.github.com"), 443, 0))?;
        let req = handle(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            w!("/repos/MoncefAfif/Unlatch/releases/latest"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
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
            if data.len() + n as usize > 512 * 1024 {
                return Err("Unexpected release metadata size.".into());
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
pub(crate) fn check() -> Result<Option<String>, String> {
    parse(&fetch()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "live GitHub lookup requires UNLATCH_TEST_GITHUB=1"]
    fn github_live_check() {
        if std::env::var("UNLATCH_TEST_GITHUB").as_deref() == Ok("1") {
            check().expect("public release check");
        }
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
