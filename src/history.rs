//! Per-user cleanup summaries and guarded storage for local state.
//! Never record registry values or commands in history. Filenames are fixed.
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
        .and_then(|dir| append(&dir, Event::new(app, action, detail, success)))
        .map_err(|e| e.to_string())
}

pub fn load() -> Result<Vec<Event>, String> {
    local()
        .and_then(|dir| read(&dir.join("Unlatch")))
        .map_err(|e| e.to_string())
}

pub fn clear(reviewed: Option<&[Event]>) -> Result<(), String> {
    local()
        .and_then(|dir| clear_reviewed(&dir, reviewed))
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
    let file = match open(&dir.join(FILE)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        other => other?,
    };
    decode(&file)
}

fn decode(mut file: &File) -> io::Result<Vec<Event>> {
    let size = file.metadata()?.len();
    if !(1..=MAX_BYTES).contains(&size) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid history file size.",
        ));
    }
    let mut bytes = vec![0; size as usize];
    file.read_exact(&mut bytes)?;
    let data =
        crypt(CONTEXT, &bytes, false).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let events: Vec<Event> =
        serde_json::from_slice(&data).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if events.len() > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid history length.",
        ));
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
    open_temp(&dir.join(TEMP), true)
}

fn open_temp(path: &Path, clean_stale: bool) -> io::Result<File> {
    // A previous crash may have left a temporary ciphertext. A live writer
    // holds an exclusive handle so another process cannot remove its file.
    if clean_stale {
        remove_if_present(path)?;
    }
    OpenOptions::new()
        .write(true)
        .access_mode(GENERIC_WRITE | DELETE)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

const PORTABLE: &str = "Unlatch.settings.json";
const PORTABLE_LIMIT: usize = 8192;
const SEAL_OVERHEAD: usize = 64 * 1024;

fn state_limit(name: &str) -> io::Result<usize> {
    match name {
        "settings.dat" | "resume.dat" | "queue.dat" | "space.dat" | "library.dat" => {
            Ok(1024 * 1024)
        }
        "batch.dat" => Ok(4 * 1024 * 1024),
        "snapshot.dat" => Ok(10 * 1024 * 1024),
        "sessions.dat" | "recordings.dat" => Ok(32 * 1024 * 1024),
        _ => Err(io::Error::other("Unknown state file.")),
    }
}

// The caller pins the parent directory until it is done reading or replacing.
fn read_state_file(path: &Path, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut file = match read_only_handle(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    let size = file.metadata()?.len();
    if !(1..=limit as u64).contains(&size) {
        return Err(io::Error::other("Invalid state file size."));
    }
    let mut data = vec![0; size as usize];
    file.read_exact(&mut data)?;
    Ok(Some(data))
}

fn atomic_write(dest: &Path, mut temp: File, data: &[u8], allow_replace: bool) -> io::Result<()> {
    let mut write = || {
        temp.write_all(data)?;
        temp.sync_all()?;
        let replace = allow_replace
            && match deletion_handle(dest, false, false) {
                Ok(_) => true,
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) => return Err(e),
            };
        rename_handle(&temp, dest, replace)
    };
    let result = write();
    if result.is_err() {
        let _ = delete_open(temp);
    }
    result
}

fn context(name: &str) -> String {
    format!("Unlatch.State.v1/{name}")
}

fn read_state(dir: &Path, name: &str) -> io::Result<Option<Vec<u8>>> {
    let limit = state_limit(name)?;
    let _guard = match guard_path(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    let Some(data) = read_state_file(&dir.join(name), limit + SEAL_OVERHEAD)? else {
        return Ok(None);
    };
    let plain = crypt(&context(name), &data, false)?;
    if !(1..=limit).contains(&plain.len()) {
        return Err(io::Error::other("Invalid decrypted state size."));
    }
    Ok(Some(plain))
}

pub(crate) fn read_local(name: &str) -> io::Result<Option<Vec<u8>>> {
    read_state(&local()?.join("Unlatch"), name)
}

// Fixture writer for v0.10 single snapshots and sealed state compatibility.
#[cfg(test)]
fn write_state(root: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    let limit = state_limit(name)?;
    if !(1..=limit).contains(&data.len()) {
        return Err(io::Error::other("Invalid state size."));
    }
    let encrypted = crypt(&context(name), data, true)?;
    if encrypted.len() > limit + SEAL_OVERHEAD {
        return Err(io::Error::other("Encrypted state is too large."));
    }
    let _parents = guard_path(root)?;
    let dir = root.join("Unlatch");
    let _guard = ensure_directory(&dir)?;
    let temp = open_temp(&dir.join(format!("{name}.tmp")), true)?;
    // A comparison baseline is write-once until the user explicitly clears it.
    atomic_write(&dir.join(name), temp, &encrypted, name != "snapshot.dat")
}

pub(crate) fn clear_snapshot(expected: [u8; 32]) -> io::Result<()> {
    remove_snapshot(&local()?.join("Unlatch"), expected)
}

fn remove_snapshot(dir: &Path, expected: [u8; 32]) -> io::Result<()> {
    use sha2::{Digest, Sha256};
    let _guard = match guard_path(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    let temp = open_temp(&dir.join("snapshot.dat.tmp"), true)?;
    // The dialog can predate a replacement by another Unlatch window.
    // Check the encrypted store's decoded identity under the same lock used
    // by capture and keep that lock until deletion completes.
    let remove = || {
        let Some(bytes) = read_state(dir, "snapshot.dat")? else {
            return Ok(());
        };
        if <[u8; 32]>::from(Sha256::digest(&bytes)) != expected {
            return Err(io::Error::other(
                "This snapshot changed. Reload it before clearing.",
            ));
        }
        remove_if_present(&dir.join("snapshot.dat"))
    };
    remove().and(delete_open(temp))
}

// Serialize concurrent purge measurements with the same exclusive temporary
// handle used for the final replace. The aggregate contains no paths or names.
pub(crate) fn update_space(
    transform: impl FnOnce(Option<Vec<u8>>) -> io::Result<Vec<u8>>,
) -> io::Result<()> {
    update_local("space.dat", transform)
}

// Serialize read/modify/write across open windows, using the same exclusive
// temporary handle as ordinary writes. The callback runs while it is held.
pub(crate) fn update_local(
    name: &str,
    transform: impl FnOnce(Option<Vec<u8>>) -> io::Result<Vec<u8>>,
) -> io::Result<()> {
    if !matches!(
        name,
        "space.dat"
            | "resume.dat"
            | "queue.dat"
            | "settings.dat"
            | "sessions.dat"
            | "batch.dat"
            | "recordings.dat"
            | "library.dat"
    ) {
        return Err(io::Error::other("Invalid state file."));
    }
    let limit = state_limit(name)?;
    let root = local()?;
    let _parents = guard_path(&root)?;
    let dir = root.join("Unlatch");
    let _guard = ensure_directory(&dir)?;
    let temp = open_temp(&dir.join(format!("{name}.tmp")), true)?;
    let encode = || {
        let next = transform(read_state(&dir, name)?)?;
        if !(1..=limit).contains(&next.len()) {
            return Err(io::Error::other("Invalid state size."));
        }
        let sealed = crypt(&context(name), &next, true)?;
        if sealed.len() > limit + SEAL_OVERHEAD {
            return Err(io::Error::other("Encrypted state is too large."));
        }
        Ok(sealed)
    };
    match encode() {
        Ok(data) => atomic_write(&dir.join(name), temp, &data, true),
        Err(e) => {
            let _ = delete_open(temp);
            Err(e)
        }
    }
}

pub(crate) fn read_portable(dir: &Path) -> io::Result<Option<Vec<u8>>> {
    let _guard = guard_path(dir)?;
    read_state_file(&dir.join(PORTABLE), PORTABLE_LIMIT)
}

pub(crate) fn write_portable(dir: &Path, data: &[u8]) -> io::Result<()> {
    if !(1..=PORTABLE_LIMIT).contains(&data.len()) {
        return Err(io::Error::other("Invalid portable settings size."));
    }
    let _guard = guard_path(dir)?;
    // Next to a portable EXE, even an existing temporary file may belong to
    // someone else. Never unlink it or open it for writing.
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let temp = open_temp(
        &dir.join(format!(".Unlatch.{}.{nonce}.tmp", std::process::id())),
        false,
    )?;
    atomic_write(&dir.join(PORTABLE), temp, data, true)
}

// Serialize with all history writers. Check and remove using the same
// exclusive deletion handle so a newer log cannot take the reviewed one's place.
fn clear_reviewed(local: &Path, reviewed: Option<&[Event]>) -> io::Result<()> {
    let _parents = guard_path(local)?;
    let dir = local.join("Unlatch");
    let _guard = ensure_directory(&dir)?;
    let temp = pending(&dir)?;
    let result = (|| {
        let file = match deletion_handle(&dir.join(FILE), false, true) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            other => other?,
        };
        match (reviewed, decode(&file)) {
            (Some(previous), Ok(current)) if previous == current => (),
            // The explicit reset of an unreadable log must never discard a
            // subsequently readable replacement or bypass a file I/O error.
            (None, Err(e)) if e.kind() == io::ErrorKind::InvalidData => (),
            (_, Err(e)) => return Err(e),
            _ => {
                return Err(io::Error::other(
                    "History changed in another window. Refresh and review the new entries.",
                ));
            }
        }
        delete_open(file)
    })();
    result.and(delete_open(temp))
}

fn append(local: &Path, event: Event) -> io::Result<()> {
    let _parents = guard_path(local)?;
    let dir = local.join("Unlatch");
    let _guard = ensure_directory(&dir)?;
    let mut temp = pending(&dir)?;
    let dest = dir.join(FILE);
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

    // Use the same full-list review as the UI for the storage tests below.
    fn update(local: &Path, event: Option<Event>) -> io::Result<()> {
        if let Some(event) = event {
            append(local, event)
        } else {
            let seen = read(&local.join("Unlatch")).ok();
            clear_reviewed(local, seen.as_deref())
        }
    }

    #[test]
    fn clear_refuses_concurrent_changes_and_recovers_after_refresh() {
        fixture(|base, dir| {
            append(base, sample()).unwrap();
            let seen = read(dir).unwrap();
            append(base, Event::new("Other", "Restore folder", "kept", true)).unwrap();
            let current = read(dir).unwrap();
            assert!(clear_reviewed(base, Some(&seen)).is_err());
            assert!(clear_reviewed(base, None).is_err());
            assert!(!dir.join(TEMP).exists());
            assert_eq!(read(dir).unwrap(), current);
            clear_reviewed(base, Some(&current)).unwrap();
            assert!(read(dir).unwrap().is_empty());
        });
    }

    #[test]
    fn clear_compares_contents_even_when_the_row_count_is_unchanged() {
        fixture(|base, dir| {
            append(base, sample()).unwrap();
            let seen = read(dir).unwrap();
            clear_reviewed(base, Some(&seen)).unwrap();
            let mut replacement = seen[0].clone();
            replacement.success = !replacement.success;
            append(base, replacement.clone()).unwrap();
            assert!(clear_reviewed(base, Some(&seen)).is_err());
            assert_eq!(read(dir).unwrap(), [replacement]);
        });
    }

    #[test]
    fn private_files_are_bounded_and_bound_to_their_purpose() {
        fixture(|root, dir| {
            assert_eq!(read_state(dir, "resume.dat").unwrap(), None);
            assert!(write_state(root, r"..\resume.dat", b"[]").is_err());
            assert!(write_state(root, "settings.dat", &vec![0; 1024 * 1024 + 1]).is_err());
            write_state(root, "resume.dat", b"private app name").unwrap();
            let data = fs::read(dir.join("resume.dat")).unwrap();
            assert!(!data.windows(16).any(|v| v == b"private app name"));
            fs::write(dir.join("settings.dat"), data).unwrap();
            assert!(read_state(dir, "settings.dat").is_err());
            assert_eq!(
                read_state(dir, "resume.dat").unwrap().unwrap(),
                b"private app name"
            );
            write_state(root, "resume.dat", b"[]").unwrap();
            assert_eq!(read_state(dir, "resume.dat").unwrap().unwrap(), b"[]");
            assert!(!dir.join("resume.dat.tmp").exists());
            assert_eq!(state_limit("snapshot.dat").unwrap(), 10 * 1024 * 1024);
            write_state(root, "batch.dat", b"uninstall results").unwrap();
            assert_eq!(
                read_state(dir, "batch.dat").unwrap().unwrap(),
                b"uninstall results"
            );
            assert!(
                !fs::read(dir.join("batch.dat"))
                    .unwrap()
                    .windows(b"uninstall results".len())
                    .any(|chunk| chunk == b"uninstall results")
            );
        });
    }

    #[test]
    fn snapshot_requires_clear_before_replacement_and_keeps_other_state() {
        use sha2::{Digest, Sha256};
        fixture(|root, dir| {
            let reviewed = Sha256::digest(b"first").into();
            remove_snapshot(dir, reviewed).unwrap();
            write_state(root, "settings.dat", b"keep").unwrap();
            write_state(root, "snapshot.dat", b"first").unwrap();
            assert!(write_state(root, "snapshot.dat", b"second").is_err());
            assert_eq!(read_state(dir, "snapshot.dat").unwrap().unwrap(), b"first");
            remove_snapshot(dir, reviewed).unwrap();
            assert_eq!(read_state(dir, "snapshot.dat").unwrap(), None);
            assert_eq!(read_state(dir, "settings.dat").unwrap().unwrap(), b"keep");
            write_state(root, "snapshot.dat", b"second").unwrap();
            assert!(remove_snapshot(dir, reviewed).is_err());
            assert_eq!(read_state(dir, "snapshot.dat").unwrap().unwrap(), b"second");
            assert!(!dir.join("snapshot.dat.tmp").exists());
            let lock = open_temp(&dir.join("snapshot.dat.tmp"), false).unwrap();
            assert!(remove_snapshot(dir, Sha256::digest(b"second").into()).is_err());
            delete_open(lock).unwrap();
            assert_eq!(read_state(dir, "snapshot.dat").unwrap().unwrap(), b"second");
            write_state(root, "sessions.dat", b"private session").unwrap();
            assert_eq!(
                read_state(dir, "sessions.dat").unwrap().unwrap(),
                b"private session"
            );
            assert!(
                !fs::read(dir.join("sessions.dat"))
                    .unwrap()
                    .windows(15)
                    .any(|w| w == b"private session")
            );
        });
    }

    #[test]
    fn portable_settings_do_not_replace_linked_files() {
        fixture(|root, _| {
            assert!(read_portable(root).unwrap().is_none());
            write_portable(root, b"{}").unwrap();
            let dark = br#"{"theme":"Dark"}"#;
            write_portable(root, dark).unwrap();
            assert_eq!(read_portable(root).unwrap().unwrap(), dark);
            let link = root.join("unrelated");
            fs::hard_link(root.join(PORTABLE), &link).unwrap();
            assert!(write_portable(root, b"{}").is_err());
            assert!(read_portable(root).is_err());
            assert_eq!(fs::read(link).unwrap(), dark);
            assert_eq!(fs::read_dir(root).unwrap().count(), 2);
        });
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
