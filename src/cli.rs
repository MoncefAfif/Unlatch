//! Read-only commands share the desktop inventory and scan rules.
use crate::{Done, Job, Program, cleanup, inventory};
use std::{
    fs::OpenOptions,
    io::{self, Write},
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use windows_sys::Win32::{
    System::Console::{ATTACH_PARENT_PROCESS, AttachConsole},
    UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::GetActiveWindow},
};

const HELP: &str = "Unlatch  |  Desktop inventory and read-only scans
  Unlatch.exe --list                  Print inventory as JSON
  Unlatch.exe --export FILE.csv       Save a new CSV or JSON file
  Unlatch.exe --scan \"App name\"       Scan for leftovers without cleaning
  Unlatch.exe --deep-scan NAME         Preview exact and rule-based matches as JSON\n  Unlatch.exe --version               Show the version
In PowerShell, pipe to Out-Host to wait for this GUI executable.";
pub(crate) fn entry() -> i32 {
    // SAFETY: no pointer arguments. Already attached in debug builds.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    match run(&args) {
        Ok(()) => 0,
        Err(e) => {
            let _ = writeln!(io::stderr(), "Unlatch: {e}");
            1
        }
    }
}
fn inventory_rows() -> Result<Vec<Program>, String> {
    let (apps, warnings) = inventory::list_with_warnings()?;
    if !warnings.is_empty() {
        return Err(
            "Incomplete inventory. Review warnings in Installed apps before exporting.".into(),
        );
    }
    Ok(apps)
}
fn run(args: &[std::ffi::OsString]) -> Result<(), String> {
    let option = args.first().and_then(|a| a.to_str()).unwrap_or_default();
    let bytes = match (option, args.len()) {
        ("--help" | "-h", 1) => HELP.as_bytes().to_vec(),
        ("--version", 1) => env!("CARGO_PKG_VERSION").as_bytes().to_vec(),
        _ if cfg!(feature = "preview") => return Err("Disabled in sample mode.".into()),
        ("--list", 1) => encode(&inventory_rows()?, false)?,
        ("--export", 2) => return export(&inventory_rows()?, Path::new(&args[1])),
        ("--scan" | "--deep-scan", 2) => {
            let name = args[1]
                .to_str()
                .ok_or("Expected a Unicode app name.")?
                .trim();
            if name.is_empty() || name.len() > 512 || name.chars().any(char::is_control) {
                return Err("Expected an app name.".into());
            }
            if option == "--deep-scan" {
                let value = crate::deep::json(name)?;
                return writeln!(io::stdout().lock(), "{value}").map_err(|e| e.to_string());
            }
            let Done::Scanned(r, _, _) = Job::Scan(Program {
                name: name.to_owned(),
                ..Default::default()
            })
            .run(&AtomicBool::new(false))?
            else {
                return Err("Scan unavailable.".into());
            };
            serde_json::to_vec_pretty(&serde_json::json!({
                "folders":r.found.iter().map(|f|f.path.to_string_lossy()).collect::<Vec<_>>(),
                "caches":r.found.iter().flat_map(|parent|parent.caches.iter()).map(|cache|serde_json::json!({
                    "path":cache.path.to_string_lossy(), "bytes":cache.bytes,
                    "personal_data":cache.preview.personal_data(),
                    "eligible_for_review":r.blocked.is_none() && !cache.preview.personal_data()
                })).collect::<Vec<_>>(),
                "registry":r.registry.iter().map(|f|f.path()).collect::<Vec<_>>(),
                "review_only":r.blocked, "warnings":r.warnings
            }))
            .map_err(|e| e.to_string())?
        }
        _ => return Err(HELP.into()),
    };
    let mut out = io::stdout().lock();
    out.write_all(&bytes)
        .and_then(|_| out.write_all(b"\n"))
        .map_err(|e| e.to_string())
}
pub(crate) fn cell(s: &str) -> String {
    let sanitized = s.replace(['\n', '\r', '\t', '\0'], " ");
    let first = sanitized
        .trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}');
    let prefix = if first.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠']) {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", sanitized.replace('"', "\"\""))
}
fn encode(apps: &[Program], csv: bool) -> Result<Vec<u8>, String> {
    if !csv {
        let rows:Vec<_>=apps.iter().map(|a|serde_json::json!({
            "name":a.name,"publisher":a.publisher,"version":a.version,"installed":a.installed,
            "size_kb":a.size_kb,"per_user":a.per_user,"registry_view_bits":if a.is_32bit{32}else{64}
        })).collect();
        return serde_json::to_vec_pretty(&rows).map_err(|e| e.to_string());
    }
    let mut s = String::from(
        "\u{feff}name,publisher,version,installed,size_kb,per_user,registry_view_bits\r\n",
    );
    for a in apps {
        s.push_str(&format!(
            "{},{},{},{},{},{},{}\r\n",
            cell(&a.name),
            cell(&a.publisher),
            cell(&a.version),
            cell(&a.installed),
            a.size_kb,
            a.per_user,
            if a.is_32bit { 32 } else { 64 }
        ));
    }
    Ok(s.into_bytes())
}
pub(crate) fn export(apps: &[Program], path: &Path) -> Result<(), String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    let csv = match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "csv" => true,
        "json" => false,
        _ => return Err("Choose a .csv or .json file.".into()),
    };
    save_new(&path, &encode(apps, csv)?)
}
pub(crate) fn save_report(path: &Path, text: &str) -> Result<(), String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
    {
        return Err("Choose a new .txt file.".into());
    }
    save_new(&path, text.as_bytes())
}
pub(crate) fn save_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path
        .file_name()
        .is_none_or(|n| n.to_string_lossy().contains(':'))
        || path
            .to_string_lossy()
            .get(2..)
            .is_none_or(|s| s.contains(':'))
    {
        return Err("Use a local file name.".into());
    }
    use windows_sys::Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
    };
    let Some(std::path::Component::Prefix(prefix)) = path.components().next() else {
        return Err("Expected a drive letter.".into());
    };
    let std::path::Prefix::Disk(letter) = prefix.kind() else {
        return Err("Choose a local drive.".into());
    };
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is a terminated UTF-16 drive root.
    if !matches!(
        unsafe { GetDriveTypeW(root.as_ptr()) },
        DRIVE_FIXED | DRIVE_REMOVABLE
    ) {
        return Err("Choose a local drive.".into());
    }
    let _guards =
        cleanup::guard_path(path.parent().ok_or("Missing folder.")?).map_err(|e| e.to_string())?;

    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("Choose a new file. {e}"))?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())
}
pub(crate) fn choose(csv: bool) -> Result<Option<PathBuf>, String> {
    choose_file(if csv { "csv" } else { "json" }, "Unlatch-inventory")
}
pub(crate) fn choose_file(ext: &str, base: &str) -> Result<Option<PathBuf>, String> {
    let mut buf = vec![0u16; 32768];
    let filter: Vec<_> = format!("{} (*.{ext})\0*.{ext}\0\0", ext.to_uppercase())
        .encode_utf16()
        .collect();
    let suffix: Vec<_> = ext.encode_utf16().chain([0]).collect();
    for (d, c) in buf.iter_mut().zip(format!("{base}.{ext}").encode_utf16()) {
        *d = c;
    }
    // SAFETY: zero is valid for unused fields. Pointers remain live and the
    // file buffer is writable for the full duration of the modal dialog.
    unsafe {
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = GetActiveWindow();
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrDefExt = suffix.as_ptr();
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.Flags = OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | OFN_DONTADDTORECENT
            | OFN_NOREADONLYRETURN
            | OFN_NOTESTFILECREATE;
        if GetSaveFileNameW(&mut ofn) == 0 {
            let code = CommDlgExtendedError();
            if code != 0 {
                return Err(format!("Save dialog failed ({code})."));
            }
            return Ok(None);
        }
    }
    let n = buf
        .iter()
        .position(|c| *c == 0)
        .ok_or("Invalid file name.")?;
    Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(
        &buf[..n],
    ))))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_never_overwrites_a_file_or_alternate_stream() {
        let dir = std::env::temp_dir().join(format!("unlatch-export-test-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("example.json");
        export(&[], &path).unwrap();
        assert!(export(&[Program::default()], &path).is_err());
        assert!(export(&[], &dir.join("example.json:stream.csv")).is_err());
        assert!(export(&[], &dir.join("example.cmd")).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"[]");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn spreadsheets_and_json_omit_commands() {
        let a = Program {
            name: " \t=2+2".into(),
            publisher: "café, \"test\"".into(),
            location: "secret".into(),
            command: "secret".into(),
            ..Default::default()
        };
        let rows = [a];
        let csv = String::from_utf8(encode(&rows, true).unwrap()).unwrap();
        assert!(csv.contains("\"'  =2+2\"") && csv.contains("\"café, \"\"test\"\"\""));
        assert!(!csv.contains("secret"));
        let json = String::from_utf8(encode(&rows, false).unwrap()).unwrap();
        assert!(!json.contains("secret"));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&json).unwrap()[0]["name"],
            rows[0].name
        );
        for prefix in ["@", "-", "+", "\n=", "\u{feff}="] {
            assert!(cell(prefix).starts_with("\"'"))
        }
    }
    #[test]
    fn rejects_mutating_commands() {
        for name in ["--remove", "--uninstall", "--delete"] {
            assert!(run(&[name.into(), "anything".into()]).is_err());
        }
    }
}
