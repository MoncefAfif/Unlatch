use super::{Row, Scan, StartupStatus, base, paths, safe_text};
use crate::{cleanup, inventory::Program, model::human_bytes};
use std::{
    collections::HashSet,
    io::{self, Read, Seek, SeekFrom},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    path::{Path, PathBuf},
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::POINT,
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    },
    UI::{
        Input::KeyboardAndMouse::GetActiveWindow,
        Shell::{
            BIF_NEWDIALOGSTYLE, BIF_NONEWFOLDERBUTTON, BIF_RETURNONLYFSDIRS, BROWSEINFOW,
            SHBrowseForFolderW, SHGetPathFromIDListEx, ShellExecuteW,
        },
        WindowsAndMessaging::{
            GA_ROOT, GetAncestor, GetCursorPos, GetWindowThreadProcessId, SW_SHOWNORMAL,
            WindowFromPoint,
        },
    },
};
use winreg::{
    RegKey,
    enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        REG_BINARY, REG_EXPAND_SZ, REG_SZ,
    },
};

pub(super) fn startup_settings() -> Result<(), String> {
    // SAFETY: fixed URI and verb. Startup data never enters a shell command.
    let status = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            windows_sys::core::w!("open"),
            windows_sys::core::w!("ms-settings:startupapps"),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (status as isize) <= 32 {
        return Err("Open Settings > Apps > Startup to manage startup apps.".into());
    }
    Ok(())
}

// Never show command arguments, which may include private links or tokens.
fn startup_exe(command: &str) -> Option<&str> {
    let command = command.trim_start();
    let token = match command.strip_prefix('"') {
        Some(part) => part.split_once('"')?.0,
        None => command.split_whitespace().next()?,
    };
    (safe_text(token) && token.to_ascii_lowercase().ends_with(".exe")).then_some(token)
}

// Windows stores Task Manager's approval metadata in the native registry
// view, including Run32 for 32-bit machine entries. The payload is not a
// documented contract, so only classify known records and never write them.
fn approvals(root: &RegKey, source: &str) -> Option<RegKey> {
    let path =
        format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\{source}");
    root.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
        .ok()
}

fn startup_status(key: Option<&RegKey>, name: &str) -> StartupStatus {
    let value = key.and_then(|key| key.get_raw_value(name).ok());
    approval_status(value.as_ref())
}

fn approval_status(value: Option<&winreg::RegValue>) -> StartupStatus {
    let Some(record) = value.filter(|v| v.vtype == REG_BINARY && v.bytes.len() == 12) else {
        return StartupStatus::Unknown;
    };
    match record.bytes[..4] {
        [2 | 6, 0, 0, 0] => StartupStatus::Enabled,
        [3 | 7, 0, 0, 0] => StartupStatus::Disabled,
        _ => StartupStatus::Unknown,
    }
}

pub(super) fn startup(scan: &mut Scan, apps: &[Program]) {
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    for (hive, view, label) in [
        (HKEY_CURRENT_USER, KEY_WOW64_64KEY, "HKCU  ·  Run"),
        (
            HKEY_LOCAL_MACHINE,
            KEY_WOW64_64KEY,
            "HKLM  ·  Run  ·  64-bit",
        ),
        (
            HKEY_LOCAL_MACHINE,
            KEY_WOW64_32KEY,
            "HKLM  ·  Run  ·  32-bit",
        ),
    ] {
        let root = RegKey::predef(hive);
        let Some(key) = scan.optional(root.open_subkey_with_flags(RUN, KEY_READ | view)) else {
            continue;
        };
        let status = approvals(
            &root,
            if view == KEY_WOW64_32KEY {
                "Run32"
            } else {
                "Run"
            },
        );
        for value in key.enum_values() {
            if !scan.next() {
                return;
            }
            let Some((name, raw)) = scan.optional(value) else {
                continue;
            };
            if !safe_text(&name)
                || !matches!(raw.vtype, REG_SZ | REG_EXPAND_SZ)
                || raw.bytes.len() > 65536
                || raw.bytes.len() % 2 != 0
            {
                scan.report.skipped += 1;
                continue;
            }
            let utf16: Vec<_> = raw
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .collect();
            let command = String::from_utf16_lossy(&utf16);
            let path = startup_exe(command.trim_end_matches('\0')).unwrap_or_default();
            let app_id = (!path.is_empty())
                .then(|| paths::match_file(Path::new(path), apps).ok())
                .flatten()
                .map(|p| p.id);
            scan.push(Row {
                startup: Some(startup_status(status.as_ref(), &name)),
                title: name,
                source: label.into(),
                detail: path.into(),
                app_id,
                ..Default::default()
            });
        }
    }
    for (env, scope, hive) in [
        ("APPDATA", "User", HKEY_CURRENT_USER),
        ("ProgramData", "All users", HKEY_LOCAL_MACHINE),
    ] {
        let Some(root) = base(env) else { continue };
        let startup = root.join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        let status = approvals(&RegKey::predef(hive), "StartupFolder");
        for entry in scan.entries(&startup) {
            if !entry.dir && !entry.name.eq_ignore_ascii_case("desktop.ini") {
                scan.push(Row {
                    startup: Some(startup_status(status.as_ref(), &entry.name)),
                    title: entry.name,
                    source: format!("Startup  ·  {scope}"),
                    detail: startup.display().to_string(),
                    ..Default::default()
                });
            }
        }
    }
}

pub(super) fn browse() -> Result<Option<String>, String> {
    const ERROR: &str = "Could not read that folder. Paste a local folder path.";
    // SAFETY: synchronous dialog on the UI thread. Each successful COM
    // initialization is balanced, and the returned PIDL is released once.
    unsafe {
        if CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            return Err(ERROR.into());
        }
        let mut display = [0u16; 260];
        let info = BROWSEINFOW {
            hwndOwner: GetActiveWindow(),
            pszDisplayName: display.as_mut_ptr(),
            lpszTitle: windows_sys::core::w!("Choose a local folder to inspect"),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_NONEWFOLDERBUTTON,
            ..Default::default()
        };
        let pidl = SHBrowseForFolderW(&info);
        if pidl.is_null() {
            CoUninitialize();
            return Ok(None);
        }
        let mut buf = vec![0u16; 32768];
        let ok = SHGetPathFromIDListEx(pidl, buf.as_mut_ptr(), buf.len() as u32, 0);
        CoTaskMemFree(pidl.cast());
        CoUninitialize();
        if ok == 0 {
            return Err(ERROR.into());
        }
        let n = buf.iter().position(|c| *c == 0).ok_or(ERROR)?;
        String::from_utf16(&buf[..n])
            .map(Some)
            .map_err(|_| ERROR.into())
    }
}

fn candidate(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(exe) = lower.strip_suffix(".exe") else {
        return false;
    };
    !exe.is_empty()
        && ![
            "setup",
            "install",
            "unins",
            "updat",
            "patch",
            "crash",
            "helper",
            "maintenanceservice",
        ]
        .iter()
        .any(|prefix| exe.starts_with(prefix))
        && ![
            "setup",
            "installer",
            "updater",
            "helper",
            "crashpad_handler",
        ]
        .iter()
        .any(|suffix| exe.ends_with(suffix))
}

// Build the index once instead of allocating normalized paths for the entire
// inventory for every candidate in a large portable folder.
#[derive(Default)]
struct Registered {
    folders: HashSet<PathBuf>,
    files: HashSet<PathBuf>,
}

impl Registered {
    fn new(apps: &[Program]) -> Self {
        let mut result = Self::default();
        for p in apps {
            let location = p.location.trim_end_matches('\\').to_lowercase();
            let folder = Path::new(&location);
            let icon = p
                .icon
                .trim()
                .rsplit_once(',')
                .filter(|(_, i)| i.trim().parse::<i32>().is_ok())
                .map_or(p.icon.trim(), |(s, _)| s.trim());
            if folder.is_absolute() && folder.components().count() >= 3 {
                result.folders.insert(folder.to_path_buf());
            }
            for target in [Some(icon.trim_matches('"')), startup_exe(&p.command)]
                .into_iter()
                .flatten()
            {
                if Path::new(target).is_absolute() {
                    result.files.insert(PathBuf::from(target.to_lowercase()));
                }
            }
        }
        result
    }

    fn contains(&self, path: &Path) -> bool {
        let lower = path.to_string_lossy().to_lowercase();
        let path = Path::new(&lower);
        self.files.contains(path) || path.ancestors().any(|folder| self.folders.contains(folder))
    }
}

// Check a small, bounded PE header without invoking the executable or
// loading code from the discovery folder into the Unlatch process.
fn executable(file: &mut (impl Read + Seek)) -> io::Result<bool> {
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos)?;
    let pos = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    if &dos[0..2] != b"MZ" || !(64..=1024 * 1024).contains(&pos) {
        return Ok(false);
    }
    file.seek(SeekFrom::Start(u64::from(pos)))?;
    let mut pe = [0u8; 26];
    file.read_exact(&mut pe)?;
    let flags = u16::from_le_bytes([pe[22], pe[23]]);
    let magic = u16::from_le_bytes([pe[24], pe[25]]);
    Ok(&pe[..4] == b"PE\0\0"
        && flags & (0x2000 | 0x0002) == 0x0002
        && matches!(magic, 0x10b | 0x20b))
}

pub(super) fn portable(scan: &mut Scan, path: &Path, apps: &[Program]) -> Result<(), String> {
    paths::check_drive(path)
        .and_then(|_| cleanup::guard_path(path))
        .map_err(
            |_| "Select an existing folder on a fixed local drive, without links or junctions.",
        )?;
    let registered = Registered::new(apps);
    let mut stack = vec![(path.to_owned(), 0)];
    while let Some((folder, depth)) = stack.pop() {
        for entry in scan.entries(&folder) {
            if scan.done() {
                return Ok(());
            }
            let path = folder.join(&entry.name);
            if entry.dir {
                if depth < 4 {
                    stack.push((path, depth + 1));
                }
            } else if candidate(&entry.name) && !registered.contains(&path) {
                let Some((_guard, mut file)) = scan.optional(paths::pin(&path)) else {
                    continue;
                };
                if scan.optional(executable(&mut file)) != Some(true) {
                    continue;
                }
                let path = path.display().to_string();
                scan.push(Row {
                    title: entry.name,
                    source: human_bytes(entry.bytes),
                    detail: path.clone(),
                    copy: Some(("Copy path", path)),
                    ..Default::default()
                });
            }
        }
    }
    Ok(())
}

fn pointed_executable() -> Result<PathBuf, String> {
    const MISSING: &str = "Point at a visible window belonging to another app and try again.";
    let mut point = POINT::default();
    let mut pid = 0;
    // SAFETY: sample the current cursor only once. No hooks or injected
    // messages. Windows owns the HWND and fills our local process ID.
    let window = unsafe {
        if GetCursorPos(&mut point) == 0 {
            return Err(MISSING.into());
        }
        let root = GetAncestor(WindowFromPoint(point), GA_ROOT);
        if root.is_null()
            || GetWindowThreadProcessId(root, &mut pid) == 0
            || pid == 0
            || pid == std::process::id()
        {
            return Err(MISSING.into());
        }
        root
    };
    let (path, _handle) = process_image(pid)?;
    let mut check = 0;
    // SAFETY: repeat the owner check with the process handle still open.
    if unsafe { GetWindowThreadProcessId(window, &mut check) } == 0 || check != pid {
        return Err(MISSING.into());
    }
    Ok(path)
}

fn process_image(pid: u32) -> Result<(PathBuf, OwnedHandle), String> {
    const DENIED: &str = "Windows did not allow access to this app's executable path.";
    // SAFETY: query-only access and no inherited handles. OwnedHandle takes
    // over the single successful open. The path buffer length is in UTF-16 units.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return Err(DENIED.into());
        }
        let process = OwnedHandle::from_raw_handle(handle);
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(process.as_raw_handle(), 0, buf.as_mut_ptr(), &mut len) == 0 {
            return Err(DENIED.into());
        }
        let name = String::from_utf16(&buf[..len as usize]).map_err(|_| DENIED)?;
        if !safe_text(&name) {
            return Err(DENIED.into());
        }
        Ok((PathBuf::from(name), process))
    }
}

pub(super) fn hunter(scan: &mut Scan, apps: &[Program]) -> Result<(), String> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        if scan.done() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    if scan.done() {
        return Ok(());
    }
    let path = pointed_executable()?;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let (title, source, app_id) = match paths::match_file(&path, apps) {
        Ok(app) => (app.name, name, Some(app.id)),
        Err(reason) => (name, reason, None),
    };
    let detail = path.display().to_string();
    scan.push(Row {
        title,
        source,
        detail: detail.clone(),
        app_id,
        copy: Some(("Copy path", detail)),
        ..Default::default()
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunter_queries_the_test_runner_using_limited_access() {
        let (path, _handle) = process_image(std::process::id()).unwrap();
        assert_eq!(
            path.canonicalize().unwrap(),
            std::env::current_exe().unwrap().canonicalize().unwrap()
        );
        let mut scan = Scan::default();
        scan.progress
            .stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
        hunter(&mut scan, &[]).unwrap();
        assert!(scan.report.rows.is_empty());
    }

    #[test]
    fn portable_folder_inspection_is_bounded_and_read_only() {
        let mut sample = crate::discovery::tests::Sample::new();
        // A header fixture only. No executable or runnable section.
        let mut fixture = [0u8; 90];
        fixture[..2].copy_from_slice(b"MZ");
        fixture[60] = 64;
        fixture[64..68].copy_from_slice(b"PE\0\0");
        fixture[86] = 2;
        fixture[88..].copy_from_slice(&0x20bu16.to_le_bytes());
        for label in [
            r"Nested\Viewer.exe",
            r"Nested\Setup.exe",
            r"Registered\Demo.exe",
            r"a\b\c\d\e\TooDeep.exe",
        ] {
            sample.add(label, &fixture);
        }
        sample.add("rename.exe", b"plain text");
        let mut scan = Scan::default();
        let installed = [Program {
            location: sample.root.join("Registered").display().to_string(),
            ..Default::default()
        }];
        portable(&mut scan, &sample.root, &installed).unwrap();
        assert_eq!(scan.report.rows.len(), 1);
        assert_eq!(scan.report.rows[0].title, "Viewer.exe");
        assert_eq!(
            std::fs::read(sample.root.join(r"Nested\Viewer.exe")).unwrap(),
            fixture
        );
        assert_eq!(scan.report.skipped, 1);
    }

    #[test]
    fn interface_startup_status_requires_a_known_windows_record() {
        assert_eq!(startup_status(None, "No record"), StartupStatus::Unknown);
        let mut record = winreg::RegValue {
            vtype: REG_BINARY,
            bytes: vec![0; 12],
        };
        for (code, expected) in [
            (2, StartupStatus::Enabled),
            (6, StartupStatus::Enabled),
            (3, StartupStatus::Disabled),
            (7, StartupStatus::Disabled),
            (0, StartupStatus::Unknown),
            (8, StartupStatus::Unknown),
        ] {
            record.bytes[0] = code;
            assert_eq!(approval_status(Some(&record)), expected);
        }
        record.bytes[0] = 3;
        record.bytes[11] = 1;
        assert_eq!(approval_status(Some(&record)), StartupStatus::Disabled);
        record.bytes[1] = 1;
        assert_eq!(approval_status(Some(&record)), StartupStatus::Unknown);
        record.bytes[1] = 0;
        record.vtype = REG_SZ;
        assert_eq!(approval_status(Some(&record)), StartupStatus::Unknown);
        record.vtype = REG_BINARY;
        record.bytes.truncate(4);
        assert_eq!(approval_status(Some(&record)), StartupStatus::Unknown);
    }

    #[test]
    fn startup_only_shows_executable_without_private_arguments() {
        assert_eq!(
            startup_exe(r#""C:\A B\demo.exe" --session token"#),
            Some(r"C:\A B\demo.exe")
        );
        assert_eq!(startup_exe(r"C:\Demo.exe token"), Some(r"C:\Demo.exe"));
        assert_eq!(startup_exe(r#"C:\Unquoted Test\demo.exe /secret"#), None);
        assert_eq!(startup_exe(r#""C:\Unclosed.exe"#), None);
    }

    #[test]
    fn portable_candidates_exclude_installers_and_registered_folders() {
        assert!(candidate("NotesPortable.EXE"));
        for name in [
            "Setup.exe",
            "helper.exe",
            "unins000.exe",
            "Update.exe",
            "app.exe.config",
        ] {
            assert!(!candidate(name));
        }
        let apps = [Program {
            location: r"C:\Demo\".into(),
            icon: r#""C:\Else\icon.exe",0"#.into(),
            ..Default::default()
        }];
        let index = Registered::new(&apps);
        assert!(index.contains(Path::new(r"c:\demo\bin\app.exe")));
        assert!(index.contains(Path::new(r"C:\else\ICON.EXE")));
        assert!(!index.contains(Path::new(r"C:\demonstration\app.exe")));
    }

    #[test]
    fn portable_pe_check_skips_dlls_and_invalid_offsets() {
        let mut fixture = [0u8; 90];
        fixture[..2].copy_from_slice(b"MZ");
        fixture[60] = 64;
        fixture[64..68].copy_from_slice(b"PE\0\0");
        fixture[86] = 2;
        fixture[88..].copy_from_slice(&0x20bu16.to_le_bytes());
        assert!(executable(&mut io::Cursor::new(fixture)).unwrap());
        fixture[87] = 0x20;
        assert!(!executable(&mut io::Cursor::new(fixture)).unwrap());
        fixture[63] = 255;
        assert!(!executable(&mut io::Cursor::new(fixture)).unwrap());
    }

    #[test]
    fn reject_broad_or_remote_folder_scans() {
        for folder in [
            r"C:\",
            r"\\server\share",
            r"C:\test\..\Windows",
            "%TEMP%",
            "relative",
        ] {
            assert!(portable(&mut Scan::default(), Path::new(folder), &[]).is_err());
        }
    }
}
