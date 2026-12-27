//! Per-user cleanup summaries only. Never record registry values or commands.
//! Filenames are fixed. No application-supplied string becomes a path.
use crate::{
    cleanup::{
        delete_open, deletion_handle, ensure_directory, guard_path, known_folder, read_only_handle,
        rename_handle,
    },
    registry::vault::crypt,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::GENERIC_WRITE,
    Storage::FileSystem::{DELETE, FILE_FLAG_OPEN_REPARSE_POINT, GetDriveTypeW},
    System::WindowsProgramming::DRIVE_FIXED,
    UI::Shell::CSIDL_LOCAL_APPDATA,
};

const LIMIT: usize = 200;
const MAX_BYTES: u64 = 1024 * 1024;
const FILE: &str = "history.dat";
const TEMP: &str = "history.dat.tmp";
const CONTEXT: &str = "Unlatch.History.v1";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub time: u64,
    pub app: String,
    pub action: String,
    pub detail: String,
    pub success: bool,
}

impl Event {
    fn new(app: &str, action: &str, detail: &str, success: bool) -> Self {
        // Bound even malformed display names and keep entries on one line.
        fn field(value: &str, limit: usize) -> String {
            value
                .chars()
                .take(limit)
                .map(|ch| if ch.is_control() { ' ' } else { ch })
                .collect()
        }
        Self {
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            app: field(app, 256),
            action: field(action, 96),
            detail: field(detail, 512),
            success,
        }
    }
}

fn local() -> io::Result<PathBuf> {
    let path = known_folder(CSIDL_LOCAL_APPDATA)?;
    let root: Vec<u16> = path
        .ancestors()
        .last()
        .ok_or_else(|| io::Error::other("Missing local drive."))?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    // SAFETY: root is a NUL-terminated path from Windows. guard_path also
    // rejects non-drive paths and reparse points before accessing any data.
    if root.len() != 4 || unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return Err(io::Error::other("History requires a local fixed drive."));
    }
    Ok(path)
}

pub fn record(app: &str, action: &str, detail: &str, success: bool) -> Result<(), String> {
    local()
        .and_then(|dir| update(&dir, Some(Event::new(app, action, detail, success))))
        .map_err(|e| e.to_string())
}

pub fn load() -> Result<Vec<Event>, String> {
    local()
        .and_then(|dir| read(&dir.join("Unlatch")))
        .map_err(|e| e.to_string())
}

pub fn clear() -> Result<(), String> {
    local()
        .and_then(|dir| update(&dir, None))
        .map_err(|e| e.to_string())
}

fn read(dir: &Path) -> io::Result<Vec<Event>> {
    read_with(dir, read_only_handle)
}

fn read_with(dir: &Path, open: impl FnOnce(&Path) -> io::Result<File>) -> io::Result<Vec<Event>> {
    let _guards = match guard_path(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        other => other?,
    };
    let mut file = match open(&dir.join(FILE)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        other => other?,
    };
    let size = file.metadata()?.len();
    if !(1..=MAX_BYTES).contains(&size) {
        return Err(io::Error::other("Invalid history file size."));
    }
    let mut bytes = vec![0; size as usize];
    file.read_exact(&mut bytes)?;
    let events: Vec<Event> = serde_json::from_slice(&crypt(CONTEXT, &bytes, false)?)?;
    if events.len() > LIMIT {
        return Err(io::Error::other("Invalid history length."));
    }
    Ok(events)
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match deletion_handle(path, false, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        file => delete_open(file?),
    }
}

fn pending(dir: &Path) -> io::Result<File> {
    let path = dir.join(TEMP);
    // A previous crash may have left a temporary ciphertext. A live writer
    // holds an exclusive handle so another process cannot remove its file.
    remove_if_present(&path)?;
    OpenOptions::new()
        .write(true)
        .access_mode(GENERIC_WRITE | DELETE)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

fn update(local: &Path, event: Option<Event>) -> io::Result<()> {
    let _parents = guard_path(local)?;
    let dir = local.join("Unlatch");
    let _guard = ensure_directory(&dir)?;
    let mut temp = pending(&dir)?;
    let dest = dir.join(FILE);
    let Some(event) = event else {
        let result = remove_if_present(&dest);
        return result.and(delete_open(temp));
    };
    let write = || {
        // Do not replace unreadable history. An explicit clear can reset it.
        // A read-only log is viewable but must never be replaced.
        let mut events = read_with(&dir, |path| deletion_handle(path, false, true))?;
        events.insert(0, event);
        events.truncate(LIMIT);
        let encrypted = crypt(CONTEXT, &serde_json::to_vec(&events)?, true)?;
        if encrypted.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("History exceeds its size limit."));
        }
        temp.write_all(&encrypted)?;
        temp.sync_all()?;
        rename_handle(&temp, &dest, true)
    };
    let result = write();
    if result.is_err() {
        let _ = delete_open(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture(run: impl FnOnce(&Path, &Path)) {
        let base = std::env::temp_dir().join(format!(
            "unlatch-history-{}-{}-{:?}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            std::thread::current().id()
        ));
        fs::create_dir(&base).unwrap();
        run(&base, &base.join("Unlatch"));
        fs::remove_dir_all(base).unwrap();
    }

    fn sample() -> Event {
        Event::new("Example Editor", "Quarantine", "1 folder", true)
    }

    #[test]
    fn history_is_encrypted_newest_first_and_clear_leaves_backups() {
        fixture(|base, dir| {
            assert!(read(dir).unwrap().is_empty());
            assert!(!dir.exists());
            let first = sample();
            let last = Event::new("Studio", "Restore", "Folder occupied", false);
            update(base, Some(first.clone())).unwrap();
            update(base, Some(last.clone())).unwrap();
            assert_eq!(read(dir).unwrap(), [last, first]);
            let raw = fs::read(dir.join(FILE)).unwrap();
            let name = b"Example Editor";
            assert!(!raw.windows(name.len()).any(|w| w == name));
            assert!(crypt("Unlatch.RegistryBackup.v1/test", &raw, false).is_err());
            let backup = dir.join("RegistryBackups");
            fs::create_dir(&backup).unwrap();
            fs::write(backup.join("sample"), b"keep").unwrap();
            update(base, None).unwrap();
            assert!(!dir.join(FILE).exists());
            assert!(!dir.join(TEMP).exists());
            assert_eq!(fs::read(backup.join("sample")).unwrap(), b"keep");
        });
    }

    #[test]
    fn history_caps_fields_and_discards_only_oldest_entry() {
        fixture(|base, dir| {
            let long = "🦀".repeat(1024);
            let event = Event::new(&long, "one\nline", &long, true);
            assert_eq!(event.app.chars().count(), 256);
            assert_eq!(event.detail.chars().count(), 512);
            assert_eq!(event.action, "one line");
            fs::create_dir(dir).unwrap();
            let mut full = vec![event.clone(); LIMIT];
            full.last_mut().unwrap().app = "oldest".into();
            let raw = crypt(CONTEXT, &serde_json::to_vec(&full).unwrap(), true).unwrap();
            fs::write(dir.join(FILE), raw).unwrap();
            let new = sample();
            update(base, Some(new.clone())).unwrap();
            let kept = read(dir).unwrap();
            assert_eq!(kept.len(), LIMIT);
            assert_eq!(kept[0], new);
            assert!(kept[1..].iter().all(|entry| *entry == event));
        });
    }

    #[test]
    fn read_only_history_can_be_viewed_but_not_changed() {
        fixture(|base, dir| {
            let entry = sample();
            update(base, Some(entry.clone())).unwrap();
            let path = dir.join(FILE);
            let original = fs::read(&path).unwrap();
            let writable = fs::metadata(&path).unwrap().permissions();
            let mut protected = writable.clone();
            protected.set_readonly(true);
            fs::set_permissions(&path, protected).unwrap();
            assert_eq!(read(dir).unwrap(), [entry]);
            assert!(update(base, Some(sample())).is_err());
            assert!(update(base, None).is_err());
            assert_eq!(fs::read(&path).unwrap(), original);
            assert!(!dir.join(TEMP).exists());
            fs::set_permissions(&path, writable).unwrap();
            update(base, None).unwrap();
        });
    }

    #[test]
    fn viewing_history_needs_no_delete_sharing() {
        fixture(|base, dir| {
            let entry = sample();
            update(base, Some(entry.clone())).unwrap();
            let _viewer = OpenOptions::new()
                .read(true)
                .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ)
                .open(dir.join(FILE))
                .unwrap();
            assert_eq!(read(dir).unwrap(), [entry]);
            assert!(update(base, Some(sample())).is_err());
            assert!(update(base, None).is_err());
        });
    }

    #[test]
    fn damaged_history_requires_explicit_clear() {
        fixture(|base, dir| {
            fs::create_dir(dir).unwrap();
            let path = dir.join(FILE);
            fs::write(&path, b"damaged").unwrap();
            assert!(read(dir).is_err());
            assert!(update(base, Some(sample())).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"damaged");
            assert!(!dir.join(TEMP).exists());
            File::create(&path).unwrap().set_len(MAX_BYTES + 1).unwrap();
            assert!(read(dir).is_err());
            update(base, None).unwrap();
            assert!(read(dir).unwrap().is_empty());
        });
    }

    #[test]
    fn linked_files_and_concurrent_writes_are_refused() {
        fixture(|base, dir| {
            update(base, Some(sample())).unwrap();
            let original = fs::read(dir.join(FILE)).unwrap();
            let active = pending(dir).unwrap();
            assert!(update(base, None).is_err());
            assert!(update(base, Some(sample())).is_err());
            // Simulate a crash that left an unfinished temporary file.
            drop(active);
            update(base, Some(sample())).unwrap();
            assert_eq!(read(dir).unwrap().len(), 2);
            fs::hard_link(dir.join(FILE), dir.join("other")).unwrap();
            assert!(read(dir).is_err());
            assert!(update(base, None).is_err());
            fs::write(dir.join("decoy"), &original).unwrap();
            fs::hard_link(dir.join("decoy"), dir.join(TEMP)).unwrap();
            assert!(update(base, Some(sample())).is_err());
            assert_eq!(fs::read(dir.join("decoy")).unwrap(), original);
        });
    }
}
