//! Only exact app folders below known per-user AppData roots are eligible.
//! Quarantine and restore both rename one directory without replacing files.

use crate::inventory::Program;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    mem::{offset_of, size_of},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr,
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_RENAME_INFO, FILE_SHARE_READ, FILE_SHARE_WRITE, FileRenameInfo,
        GetFileInformationByHandle, SetFileInformationByHandle,
    },
    UI::Shell::{CSIDL_APPDATA, CSIDL_LOCAL_APPDATA, SHGetFolderPathW},
};

#[derive(Clone, Debug)]
pub struct Finding {
    pub path: PathBuf,
    pub reason: String,
    pub bytes: u64,
    identity: Identity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backup {
    pub id: String,
    pub original: PathBuf,
    pub app: String,
    pub created: u64,
    pub bytes: u64,
    publisher: String,
    identity: Identity,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Identity {
    volume: u32,
    index: u64,
    created: u64,
}

struct Roots {
    local: PathBuf,
    roaming: PathBuf,
}

pub fn scan(app: &Program) -> Result<Vec<Finding>, String> {
    Roots::current()
        .and_then(|roots| roots.scan(app))
        .map_err(|e| e.to_string())
}

pub fn quarantine(app: &Program, finding: &Finding) -> Result<Backup, String> {
    Roots::current()
        .and_then(|roots| roots.quarantine(app, finding))
        .map_err(|e| e.to_string())
}

pub fn backups() -> Result<Vec<Backup>, String> {
    Roots::current()
        .and_then(|roots| roots.backups())
        .map_err(|e| e.to_string())
}

pub fn show_storage() -> Result<(), String> {
    let path = Roots::current().map_err(|e| e.to_string())?.vault();
    let _guard = guard_path(&path).map_err(|e| e.to_string())?;
    let folder: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a null-terminated, validated, existing folder in local AppData.
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            ptr::null_mut(),
            windows_sys::core::w!("explore"),
            folder.as_ptr(),
            ptr::null(),
            ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    };
    if (result as isize) <= 32 {
        Err("Windows could not open the recovery folder.".into())
    } else {
        Ok(())
    }
}

pub fn restore(backup: &Backup) -> Result<(), String> {
    Roots::current()
        .and_then(|roots| roots.restore(backup))
        .map_err(|e| e.to_string())
}

fn known_folder(csidl: u32) -> io::Result<PathBuf> {
    let mut buf = [0; 260];
    // SAFETY: SHGetFolderPathW receives a MAX_PATH-sized UTF-16 buffer.
    let hr = unsafe {
        SHGetFolderPathW(
            ptr::null_mut(),
            csidl as i32,
            ptr::null_mut(),
            0,
            buf.as_mut_ptr(),
        )
    };
    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
    if hr != 0 || n == 0 {
        return Err(io::Error::other("Windows could not locate AppData."));
    }
    Ok(std::ffi::OsString::from_wide(&buf[..n]).into())
}

// Display names, publishers and manifests are all untrusted input. In particular
// reject DOS aliases, streams, device names, separators and ambiguous suffixes.
fn safe_name(name: &str) -> bool {
    if name.trim() != name
        || name.ends_with('.')
        || name.is_empty()
        || name.len() > 200
        || name
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*~"#.contains(c))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_uppercase();
    !matches!(
        stem.as_str(),
        "" | "AUX" | "CON" | "CONIN$" | "CONOUT$" | "PRN" | "NUL"
    ) && !stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
}

fn dedicated(name: &str) -> bool {
    safe_name(name)
        && name.chars().filter(|c| c.is_alphanumeric()).count() >= 3
        && !matches!(
            name.to_lowercase().as_str(),
            "unlatch"
                | "microsoft"
                | "windows"
                | "system"
                | "system32"
                | "programs"
                | "packages"
                | "program files"
                | "programdata"
                | "common files"
                | "comms"
                | "application data"
                | "appdata"
                | "local"
                | "locallow"
                | "roaming"
                | "temp"
                | "tmp"
                | "cache"
                | "data"
                | "apps"
                | "config"
                | "settings"
                | "logs"
                | "common"
                | "package cache"
                | "package data"
                | "publishers"
                | "credentials"
                | "onedrive"
                | "windowsapps"
                | "connecteddevicesplatform"
                | "crashdumps"
                | "google"
                | "adobe"
                | "mozilla"
                | "apple"
                | "nvidia"
                | "intel"
                | "amd"
                | "virtualstore"
                | "fonts"
                | "history"
                | "start menu"
                | "desktop"
                | "downloads"
                | "documents"
                | "protect"
                | "crypto"
                | "vault"
                | "windows nt"
                | "network"
                | "identities"
                | "user data"
                | "profiles"
                | "drivers"
                | "code cache"
                | "runtime"
                | "shared"
        )
}

pub fn app_folder(name: &str) -> &str {
    [" (x64)", " (x86)", " (64-bit)", " (32-bit)"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name)
}

impl Roots {
    fn current() -> io::Result<Self> {
        Ok(Self {
            local: known_folder(CSIDL_LOCAL_APPDATA)?,
            roaming: known_folder(CSIDL_APPDATA)?,
        })
    }

    fn candidates(&self, app: &str, publisher: &str) -> Vec<(PathBuf, &'static str)> {
        let mut paths = vec![];
        let name = app_folder(app);
        if !dedicated(name) || name.eq_ignore_ascii_case(publisher) {
            return paths;
        }
        for root in [&self.local, &self.roaming] {
            paths.push((root.join(name), "Matches application name"));
            if dedicated(publisher) {
                paths.push((
                    root.join(publisher).join(name),
                    "Matches publisher and application",
                ));
            }
        }
        paths
    }

    fn validate(&self, app: &str, publisher: &str, path: &Path) -> io::Result<()> {
        if self
            .candidates(app, publisher)
            .iter()
            .any(|(valid, _)| valid.as_os_str() == path.as_os_str())
        {
            Ok(())
        } else {
            Err(io::Error::other("This is not an eligible AppData folder."))
        }
    }

    fn scan(&self, app: &Program) -> io::Result<Vec<Finding>> {
        let mut result = vec![];
        for (path, reason) in self.candidates(&app.name, &app.publisher) {
            // Ignore missing, unreadable, linked or oversized trees.
            if let Ok((identity, bytes)) = inspect(&path) {
                result.push(Finding {
                    path,
                    reason: reason.into(),
                    bytes,
                    identity,
                });
            }
        }
        Ok(result)
    }

    fn vault(&self) -> PathBuf {
        self.local.join("Unlatch").join("Quarantine")
    }

    fn quarantine(&self, app: &Program, finding: &Finding) -> io::Result<Backup> {
        let path = &finding.path;
        self.validate(&app.name, &app.publisher, path)?;
        let _parents = guard_parents(path)?;
        let source = directory(path, true)?;
        if identity(&source)? != finding.identity || tree_size(path)? != finding.bytes {
            return Err(io::Error::other("The folder changed. Run a new scan."));
        }

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?;
        let backup = Backup {
            id: format!("{:032x}", now.as_nanos()),
            app: app.name.clone(),
            publisher: app.publisher.clone(),
            original: path.clone(),
            created: now.as_secs(),
            bytes: finding.bytes,
            identity: finding.identity.clone(),
        };
        let manifest = serde_json::to_vec_pretty(&backup)?;
        if manifest.len() > MANIFEST_LIMIT as usize {
            return Err(io::Error::other("Backup metadata exceeds the size limit."));
        }

        let vault = self.vault();
        let _local = guard_path(&self.local)?;
        let _app_dir = ensure_directory(&self.local.join("Unlatch"))?;
        let _vault = ensure_directory(&vault)?;
        let slot = vault.join(&backup.id);
        fs::create_dir(&slot)?;
        let _slot = directory(&slot, false)?;
        // Persist recovery metadata first. An interrupted move leaves the data
        // in its original location or in a fully described backup.
        let mut file = File::create_new(slot.join("manifest.json"))?;
        file.write_all(&manifest)?;
        file.sync_all()?;
        move_folder(&source, &slot.join("data"))?;
        Ok(backup)
    }

    fn read_backup(&self, slot: &Path) -> io::Result<Backup> {
        let _slot = directory(slot, false)?;
        let data = directory(&slot.join("data"), false)?;
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(slot.join("manifest.json"))?;
        let meta = file.metadata()?;
        if !meta.is_file() || linked(&meta) || meta.len() > MANIFEST_LIMIT {
            return Err(io::Error::other("Invalid backup metadata."));
        }
        let backup: Backup = serde_json::from_reader(file.take(MANIFEST_LIMIT))?;
        if !valid_id(&backup.id)
            || slot.file_name() != Some(backup.id.as_ref())
            || identity(&data)? != backup.identity
        {
            return Err(io::Error::other("The backup does not match its manifest."));
        }
        self.validate(&backup.app, &backup.publisher, &backup.original)?;
        Ok(backup)
    }

    fn backups(&self) -> io::Result<Vec<Backup>> {
        let vault = self.vault();
        let _guard = match guard_path(&vault) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            guard => guard?,
        };
        let mut result = vec![];
        let mut damaged = false;
        for entry in fs::read_dir(&vault)? {
            let entry = entry?;
            if !valid_id(&entry.file_name().to_string_lossy()) {
                continue;
            }
            match self.read_backup(&entry.path()) {
                Ok(backup) => result.push(backup),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(_) => damaged = true,
            }
        }
        if result.is_empty() && damaged {
            return Err(io::Error::other(format!(
                "Unrecognized backup. Inspect {} manually.",
                vault.display()
            )));
        }
        result.sort_by(|a, b| b.id.cmp(&a.id));
        Ok(result)
    }

    fn restore(&self, backup: &Backup) -> io::Result<()> {
        if !valid_id(&backup.id) {
            return Err(io::Error::other("Invalid backup ID."));
        }
        let slot = self.vault().join(&backup.id);
        let slot_guard = guard_path(&slot)?;
        if self.read_backup(&slot)? != *backup {
            return Err(io::Error::other("The backup changed. Refresh the list."));
        }
        let _parents = guard_parents(&backup.original)?;
        if backup.original.try_exists()? {
            return Err(io::Error::other(
                "The original path already exists. Nothing was overwritten.",
            ));
        }
        let data = slot.join("data");
        let source = directory(&data, true)?;
        if identity(&source)? != backup.identity || tree_size(&data)? != backup.bytes {
            return Err(io::Error::other(
                "The saved folder changed. Restore it manually.",
            ));
        }
        move_folder(&source, &backup.original)?;
        // Only our own metadata is disposable. Never delete a payload or a tree.
        let _ = fs::remove_file(slot.join("manifest.json"));
        drop(slot_guard);
        let _ = fs::remove_dir(slot);
        Ok(())
    }
}

const MANIFEST_LIMIT: u64 = 64 * 1024;

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn linked(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

// Holding these handles without FILE_SHARE_DELETE prevents ancestor swaps.
// Never follow a junction, symlink or other reparse point.
fn guard_path(path: &Path) -> io::Result<Vec<File>> {
    if !path.is_absolute()
        || !matches!(path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        || path.components().any(|c| c == Component::ParentDir)
    {
        return Err(io::Error::other("Expected an absolute local path."));
    }
    let ancestors: Vec<_> = path.ancestors().filter(|p| p.parent().is_some()).collect();
    ancestors
        .into_iter()
        .rev()
        .map(|p| directory(p, false))
        .collect()
}

fn guard_parents(path: &Path) -> io::Result<Vec<File>> {
    guard_path(
        path.parent()
            .ok_or_else(|| io::Error::other("Missing parent directory."))?,
    )
}

fn directory(path: &Path, movable: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | if movable { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_dir()
        || linked(&meta)
        || (movable && meta.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0)
    {
        return Err(io::Error::other("Expected an ordinary directory."));
    }
    Ok(file)
}

fn ensure_directory(path: &Path) -> io::Result<File> {
    match fs::create_dir(path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => Err(e),
        _ => directory(path, false),
    }
}

fn identity(file: &File) -> io::Result<Identity> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle stays open and info is a writable output structure.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Identity {
        volume: info.dwVolumeSerialNumber,
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
            | u64::from(info.ftCreationTime.dwLowDateTime),
    })
}

fn inspect(path: &Path) -> io::Result<(Identity, u64)> {
    let _parents = guard_parents(path)?;
    let folder = directory(path, false)?;
    if folder.metadata()?.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0 {
        return Err(io::Error::other("System folder."));
    }
    Ok((identity(&folder)?, tree_size(path)?))
}

fn tree_size(path: &Path) -> io::Result<u64> {
    fn visit(path: &Path, remaining: &mut usize, depth: usize) -> io::Result<u64> {
        let mut bytes = 0u64;
        for entry in fs::read_dir(path)? {
            if *remaining == 0 || depth == 0 {
                return Err(io::Error::other("Folder exceeds the scan limits."));
            }
            *remaining -= 1;
            let entry = entry?;
            let meta = entry.metadata()?;
            if linked(&meta) {
                return Err(io::Error::other("Folder contains a link or reparse point."));
            }
            bytes = bytes.saturating_add(if meta.is_dir() {
                let _child = directory(&entry.path(), false)?;
                visit(&entry.path(), remaining, depth - 1)?
            } else {
                meta.len()
            });
        }
        Ok(bytes)
    }
    visit(path, &mut 100_000, 64)
}

// Rename the open directory itself, never whatever currently occupies a path.
// A zeroed ReplaceIfExists forbids overwrites even if a target appears mid-move.
fn move_folder(source: &File, destination: &Path) -> io::Result<()> {
    let name: Vec<_> = destination.as_os_str().encode_wide().collect();
    if name.len() > 32_760 || name.contains(&0) {
        return Err(io::Error::other("Unsupported destination path."));
    }
    let name_bytes = name.len() * size_of::<u16>();
    let len = size_of::<FILE_RENAME_INFO>() + name_bytes;
    let mut buffer = vec![0usize; len.div_ceil(size_of::<usize>())];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: the zeroed allocation has pointer alignment and room for the full
    // header plus UTF-16 payload. Both the buffer and handle outlive the call.
    let ok = unsafe {
        (*info).FileNameLength = name_bytes as u32;
        let target = info
            .cast::<u8>()
            .add(offset_of!(FILE_RENAME_INFO, FileName))
            .cast::<u16>();
        ptr::copy_nonoverlapping(name.as_ptr(), target, name.len());
        SetFileInformationByHandle(
            source.as_raw_handle(),
            FileRenameInfo,
            info.cast(),
            len as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> (Self, Roots, Program) {
            let temp = std::env::temp_dir().join(format!(
                "unlatch-test-{}-{}-{:?}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                std::thread::current().id(),
            ));
            fs::create_dir(&temp).unwrap();
            let roots = Roots {
                local: temp.join("Local"),
                roaming: temp.join("Roaming"),
            };
            fs::create_dir_all(roots.local.join("Sample App").join("settings")).unwrap();
            fs::create_dir(&roots.roaming).unwrap();
            fs::write(roots.local.join("Sample App/settings/data"), b"abc").unwrap();
            let app = Program {
                name: "Sample App".into(),
                publisher: "Example Co".into(),
                ..Program::default()
            };
            (Self(temp), roots, app)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            // Only the uniquely created temporary test fixture.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_exact_app_folders_are_eligible() {
        let (_temp, roots, mut app) = Fixture::new();
        fs::create_dir(roots.local.join("Sample App Pro")).unwrap();
        fs::create_dir_all(roots.roaming.join("Example Co/Sample App")).unwrap();
        app.name.push_str(" (x64)");
        let found = roots.scan(&app).unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].bytes, 3);
        assert_eq!(found[1].path, roots.roaming.join("Example Co/Sample App"));
        app.publisher.clear();
        assert_eq!(roots.scan(&app).unwrap().len(), 1);
        assert!(!roots.vault().exists());
    }

    #[test]
    fn rejects_shared_names_devices_and_path_escapes() {
        for name in [
            "",
            ".",
            "..",
            "AppData",
            "Google",
            "Microsoft",
            "Unlatch",
            "Temp",
            "Programs",
            "Sample App.",
            "Sample App ",
            "AUX.txt",
            "PRN",
            "LPT1",
            "COM¹",
            "COM1.data",
            "Test~1",
            "NUL.txt",
            "one:two",
            "a/b/c",
            r"..\Test",
            r"C:\Test",
            "X",
        ] {
            assert!(!dedicated(name), "{name}");
        }
        assert!(dedicated("7-Zip"));
        assert!(dedicated("Composer"));
        let (_temp, roots, _app) = Fixture::new();
        for publisher in ["Microsoft", "Packages", "Windows", "Unlatch", ".."] {
            let paths = roots.candidates("Sample App", publisher);
            assert_eq!(paths.len(), 2);
            assert!(paths.iter().all(
                |(p, _)| p.parent() == Some(&roots.local) || p.parent() == Some(&roots.roaming)
            ));
        }
    }

    #[test]
    fn round_trip_preserves_content_and_refuses_overwrites() {
        let (_temp, roots, app) = Fixture::new();
        let found = roots.scan(&app).unwrap().remove(0);
        let backup = roots.quarantine(&app, &found).unwrap();
        assert!(!found.path.exists());
        assert_eq!(roots.backups().unwrap(), vec![backup.clone()]);
        fs::create_dir(&found.path).unwrap();
        assert!(roots.restore(&backup).is_err());
        assert_eq!(roots.backups().unwrap().len(), 1);
        fs::remove_dir(&found.path).unwrap();
        roots.restore(&backup).unwrap();
        assert_eq!(fs::read(found.path.join("settings/data")).unwrap(), b"abc");
        assert!(roots.backups().unwrap().is_empty());
    }

    #[test]
    fn stale_finding_rejects_replacement_even_with_equal_size() {
        let (_temp, roots, app) = Fixture::new();
        let mut found = roots.scan(&app).unwrap().remove(0);
        fs::rename(&found.path, roots.local.join("Previous")).unwrap();
        fs::create_dir(&found.path).unwrap();
        fs::write(found.path.join("other"), b"xyz").unwrap();
        assert!(roots.quarantine(&app, &found).is_err());
        found.path = roots.local.join("Previous");
        assert!(roots.quarantine(&app, &found).is_err());
        assert!(!roots.vault().exists());
    }

    #[test]
    fn rejects_changed_manifests_and_traversal_ids() {
        let (_temp, roots, app) = Fixture::new();
        let found = roots.scan(&app).unwrap().remove(0);
        let mut backup = roots.quarantine(&app, &found).unwrap();
        let slot = roots.vault().join(&backup.id);
        backup.original = roots.local.join("../forged");
        fs::write(
            slot.join("manifest.json"),
            serde_json::to_vec(&backup).unwrap(),
        )
        .unwrap();
        assert!(roots.backups().is_err());
        assert!(roots.restore(&backup).is_err());
        backup.id = "../forged".into();
        assert!(roots.restore(&backup).is_err());
        assert!(slot.join("data/settings/data").is_file());
    }
}
