//! Inspect local paths without invoking dropped programs or asking the shell to
//! resolve a shortcut. The latter can access network shares to track a target.
use crate::{
    cleanup,
    inventory::{self, Program},
};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, GetDriveTypeW,
    },
    System::WindowsProgramming::DRIVE_FIXED,
};

fn local_name(s: &str) -> bool {
    let bytes = s.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1..3] == *br":\"
        && !s[3..].contains([':', '/', '*', '?', '<', '>', '"', '|'])
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && s[3..].split('\\').all(|part| {
            let file = part
                .split('.')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_uppercase();
            !part.is_empty()
                && !part.ends_with([' ', '.'])
                && !matches!(
                    file.as_str(),
                    "NUL" | "PRN" | "CON" | "AUX" | "CONIN$" | "CONOUT$"
                )
                && !["COM", "LPT"].iter().any(|prefix| {
                    file.strip_prefix(prefix).is_some_and(|n| {
                        matches!(n, "¹" | "²" | "³")
                            || (n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
                    })
                })
        })
}

pub(crate) fn check_drive(path: &Path) -> io::Result<()> {
    let s = path
        .to_str()
        .filter(|s| local_name(s))
        .ok_or_else(|| io::Error::other("Expected a local Windows path."))?;
    let drive: Vec<_> = s[..3].encode_utf16().chain([0]).collect();
    // SAFETY: the checked drive prefix is NUL-terminated.
    if unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED {
        return Err(io::Error::other("Only fixed local drives are supported."));
    }
    Ok(())
}

/// Pinned file and ancestors prevent replacement while Windows inspects a signature.
pub(crate) fn pin(path: &Path) -> io::Result<(Vec<File>, File)> {
    check_drive(path)?;
    let guards = cleanup::guard_path(
        path.parent()
            .ok_or_else(|| io::Error::other("Missing parent."))?,
    )?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || !metadata.is_file() {
        return Err(io::Error::other(
            "Expected a regular file without links or junctions.",
        ));
    }
    Ok((guards, file))
}

pub(crate) fn missing_uninstaller(app: &Program) -> Option<String> {
    if app.hidden || !app.per_user || app.id.is_empty() || app.name.is_empty() {
        return None;
    }
    let exe = inventory::executable(app).ok()?;
    if exe.to_ascii_lowercase().ends_with(r"\msiexec.exe") || exe.contains('%') {
        return None;
    }
    // A quoted executable with a definite boundary or a simple command only.
    if !app.command.starts_with('"') && exe.contains(' ') {
        return None;
    }
    let path = Path::new(&exe);
    check_drive(path).ok()?;
    // Only ERROR_FILE_NOT_FOUND or ERROR_PATH_NOT_FOUND. Access failures,
    // broken links and unavailable drives are not evidence of an orphan.
    match pin(path) {
        Err(e) if matches!(e.raw_os_error(), Some(2 | 3)) => Some(exe),
        _ => None,
    }
}

fn number(bytes: &[u8], off: usize) -> Option<usize> {
    Some(u32::from_le_bytes(bytes.get(off..off + 4)?.try_into().ok()?) as usize)
}

fn string(info: &[u8], start: usize, wide: bool) -> Option<String> {
    if start < number(info, 4)? {
        return None;
    }
    let bytes = info.get(start..)?;
    if wide {
        let words = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes);
        let mut buf = vec![];
        for word in words {
            if word == 0 {
                return String::from_utf16(&buf).ok();
            }
            buf.push(word);
        }
        None
    } else {
        let content = bytes.get(..bytes.iter().position(|b| *b == 0)?)?;
        if !content.is_ascii() {
            return None;
        }
        std::str::from_utf8(content).ok().map(str::to_owned)
    }
}

// MS-SHLLINK §§2.1 and 2.3. Accept only absolute local LinkInfo. Never use
// UNC paths, command-line arguments, environment expansion or shell item IDs.
fn shortcut(bytes: &[u8]) -> Option<String> {
    const CLSID: [u8; 16] = [1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70];
    if number(bytes, 0)? != 0x4c || bytes.get(4..20)? != CLSID {
        return None;
    }
    let flags = number(bytes, 20)?;
    if flags & 2 == 0 || flags & 0x100 != 0 {
        return None;
    }
    let mut offset = 0x4c;
    if flags & 1 != 0 {
        let size = u16::from_le_bytes(bytes.get(offset..offset + 2)?.try_into().ok()?);
        offset += 2 + size as usize;
    }
    let info = bytes.get(offset..offset + number(bytes, offset)?)?;
    let header = number(info, 4)?;
    if !(header == 28 || header >= 36)
        || header > info.len()
        || number(info, 8)? != 1
        || number(info, 20)? != 0
    {
        return None;
    }
    let vol = number(info, 12)?;
    if vol < header || number(info, vol + 4)? != DRIVE_FIXED as usize {
        return None;
    }
    let part = |ascii, unicode| {
        let position = if header >= 36 {
            number(info, unicode)?
        } else {
            0
        };
        if position != 0 {
            string(info, position, true)
        } else {
            string(info, number(info, ascii)?, false)
        }
    };
    let mut path = part(16, 28)?;
    path.push_str(&part(24, 32)?);
    local_name(&path).then_some(path)
}

pub(super) fn exe_from_drop(path: &Path) -> Result<PathBuf, String> {
    let unsupported = "Drop a local .exe or a shortcut with a fixed local executable target.";
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .ok_or(unsupported)?;
    let target = if ext.eq_ignore_ascii_case("lnk") {
        let (_pins, file) = pin(path).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        file.take(1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 1024 * 1024 {
            return Err(unsupported.into());
        }
        PathBuf::from(shortcut(&bytes).ok_or(unsupported)?)
    } else {
        path.to_path_buf()
    };
    if !target
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err(unsupported.into());
    }
    let _pin = pin(&target).map_err(|e| e.to_string())?;
    Ok(target)
}

fn icon_path(raw: &str) -> &str {
    let raw = raw.trim();
    let raw = raw
        .rsplit_once(',')
        .filter(|(_, i)| i.trim().parse::<i32>().is_ok())
        .map_or(raw, |(s, _)| s);
    raw.trim().trim_matches('"')
}

pub(crate) fn match_file(path: &Path, apps: &[Program]) -> Result<Program, String> {
    let exe = path
        .to_str()
        .filter(|s| local_name(s))
        .ok_or("Unsupported executable path.")?
        .to_ascii_lowercase();
    let target = Path::new(&exe);
    let matches = apps.iter().filter(|p| !p.hidden).filter(|p| {
        let location = p.location.trim_end_matches('\\').to_ascii_lowercase();
        let base = Path::new(&location);
        let exact = icon_path(&p.icon).eq_ignore_ascii_case(&exe)
            || inventory::executable(p).is_ok_and(|cmd| cmd.eq_ignore_ascii_case(&exe));
        // A drive or a shared parent like Program Files cannot identify an app.
        exact
            || (base.components().count() >= 4 && local_name(&location) && target.starts_with(base))
    });
    let mut matches = matches;
    let p = matches
        .next()
        .ok_or("No matching desktop registration. Search Installed apps by name.")?;
    if matches.next().is_some() {
        return Err("Several apps match this file. Choose the app from Installed apps.".into());
    }
    Ok(p.clone())
}

pub(super) fn identify(path: &Path) -> Result<Program, String> {
    match_file(&exe_from_drop(path)?, &inventory::checked_list()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_file_check_rejects_existing_files_and_protected_apps() {
        let fixture = std::env::temp_dir().join(format!(
            "Unlatch missing {}-{}.exe",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut p = Program {
            id: "Fixture".into(),
            name: "Demo".into(),
            per_user: true,
            command: format!("\"{}\" /remove", fixture.display()),
            ..Default::default()
        };
        assert_eq!(missing_uninstaller(&p).as_deref(), fixture.to_str());
        File::create_new(&fixture).unwrap();
        assert_eq!(missing_uninstaller(&p), None);
        assert_eq!(exe_from_drop(&fixture).unwrap(), fixture);
        std::fs::remove_file(fixture).unwrap();
        p.hidden = true;
        assert_eq!(missing_uninstaller(&p), None);
        p.hidden = false;
        p.per_user = false;
        assert_eq!(missing_uninstaller(&p), None);
        p.per_user = true;
        p.command = r"\\server\share\fixture.exe".into();
        assert_eq!(missing_uninstaller(&p), None);
        p.command = r"msiexec.exe /x {12345678-1234-4567-89AB-1234567890AB}".into();
        assert_eq!(missing_uninstaller(&p), None);
    }

    #[test]
    fn restricts_dropped_paths() {
        for p in [
            r"\\server\share\app.exe",
            r"\\?\C:\app.exe",
            r"C:\x\..\app.exe",
            r"D:\nul.exe",
            r"C:\app.exe:stream",
            r"C:/app.exe",
            r"C:\aux\a.exe",
            "C:\\a\u{202e}.exe",
        ] {
            assert!(!local_name(p));
        }
        assert!(local_name(r"C:\Program Files\Éditeur\App.exe"));
    }

    #[test]
    fn shortcut_offsets_are_bounded_and_network_locations_refused() {
        let mut header = vec![0; 0x4c];
        header[0] = 0x4c;
        header[4..20].copy_from_slice(&[1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70]);
        header[20] = 2;
        let mut info = vec![0; 48];
        info[4] = 28;
        info[8] = 1;
        info[12] = 28;
        info[16] = 48;
        info[28] = 20;
        info[32] = 3;
        info.extend_from_slice(b"C:\\Example\\Demo.exe\0");
        info[24] = info.len() as u8;
        info.push(0);
        info[0] = info.len() as u8;
        header.extend(info);
        assert_eq!(shortcut(&header).as_deref(), Some(r"C:\Example\Demo.exe"));
        for len in 0..header.len() {
            assert!(shortcut(&header[..len]).is_none());
        }
        header[0x4c + 8] = 3;
        assert!(shortcut(&header).is_none());
        header[0x4c + 8] = 1;
        header[0x4c + 16] = 255;
        assert!(shortcut(&header).is_none());
    }

    #[test]
    fn file_matches_refuse_ambiguity_and_broad_folders() {
        let app = Program {
            location: r"C:\Program Files\Example".into(),
            ..Default::default()
        };
        let exe = Path::new(r"c:\program files\Example\Bin\App.exe");
        assert_eq!(match_file(exe, std::slice::from_ref(&app)), Ok(app.clone()));
        assert!(match_file(exe, &[app.clone(), app]).is_err());
        let broad = Program {
            location: r"C:\Program Files".into(),
            ..Default::default()
        };
        assert!(match_file(exe, &[broad]).is_err());
        let icon = Program {
            icon: r#""C:\Program Files\Example\Bin\App.exe",0"#.into(),
            ..Default::default()
        };
        assert_eq!(
            match_file(exe, std::slice::from_ref(&icon)),
            Ok(icon.clone())
        );
    }
}
