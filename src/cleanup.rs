//! Only exact app folders below known per-user AppData roots are eligible.
//! Quarantine and restore both rename one directory without replacing files.

use crate::inventory::Program;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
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
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_ATTRIBUTE_SYSTEM, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_RENAME_INFO,
        FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo, FileRenameInfo,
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
    fingerprint: [u8; 32],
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
    // Manifests written by 0.1 have no fingerprint. Take a fresh snapshot
    // when listing them, so the confirmation binds to what was reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fingerprint: Option<[u8; 32]>,
}

#[cfg(any(test, feature = "preview"))]
pub fn sample_backup() -> Backup {
    Backup {
        id: "preview".into(),
        original: PathBuf::from(r"C:\Users\Demo\AppData\Local\Alpine Studio"),
        app: "Alpine Studio".into(),
        publisher: "Alpine Creative".into(),
        created: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .saturating_sub(7200),
        bytes: 184 * 1024 * 1024,
        identity: Identity {
            volume: 0,
            index: 0,
            created: 0,
        },
        fingerprint: None,
    }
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

#[cfg(feature = "preview")]
pub fn sample_finding() -> Finding {
    let sample = sample_backup();
    Finding {
        path: sample.original,
        reason: "Matches application name".into(),
        bytes: sample.bytes,
        identity: sample.identity,
        fingerprint: [0; 32],
    }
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

pub fn purge(backup: &Backup) -> Result<(), String> {
    Roots::current()
        .and_then(|roots| roots.purge(backup))
        .map_err(|e| e.to_string())
}

pub(crate) fn known_folder(csidl: u32) -> io::Result<PathBuf> {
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

pub(crate) fn dedicated(name: &str) -> bool {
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
            if let Ok((identity, tree)) = inspect(&path) {
                result.push(Finding {
                    path,
                    reason: reason.into(),
                    bytes: tree.bytes,
                    identity,
                    fingerprint: tree.fingerprint,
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
        if identity(&source)? != finding.identity
            || !inspect_tree(path, false)?.matches(finding.bytes, Some(finding.fingerprint))
        {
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
            fingerprint: Some(finding.fingerprint),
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
        let mut backup = self.read_manifest(slot, &data, &file)?;
        if backup.fingerprint.is_none() {
            backup.fingerprint = Some(inspect_tree(&slot.join("data"), false)?.fingerprint);
        }
        Ok(backup)
    }

    fn read_manifest(&self, slot: &Path, data: &File, file: &File) -> io::Result<Backup> {
        let meta = file.metadata()?;
        if !meta.is_file() || linked(&meta) || meta.len() > MANIFEST_LIMIT {
            return Err(io::Error::other("Invalid backup metadata."));
        }
        let backup: Backup = serde_json::from_reader(file.take(MANIFEST_LIMIT))?;
        if !valid_id(&backup.id)
            || slot.file_name() != Some(backup.id.as_ref())
            || identity(data)? != backup.identity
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
        if identity(&source)? != backup.identity
            || !inspect_tree(&data, false)?.matches(backup.bytes, backup.fingerprint)
        {
            return Err(io::Error::other(
                "The saved folder changed. Restore it manually.",
            ));
        }
        move_folder(&source, &backup.original)?;
        // Restore only removes our metadata and an empty slot.
        let _ = fs::remove_file(slot.join("manifest.json"));
        drop(slot_guard);
        let _ = fs::remove_dir(slot);
        Ok(())
    }

    fn purge(&self, backup: &Backup) -> io::Result<()> {
        if !valid_id(&backup.id) {
            return Err(io::Error::other("Invalid backup ID."));
        }
        // The only path input is an exact 32-digit slot ID. Never use
        // backup.original as a deletion target, including after a reinstall.
        let vault = self.vault();
        let _vault = guard_path(&vault)?;
        let slot = vault.join(&backup.id);
        let slot_handle = deletion_handle(&slot, true, false)?;
        for item in fs::read_dir(&slot)? {
            let name = item?.file_name();
            if name != "manifest.json" && name != "data" {
                return Err(io::Error::other(
                    "Unexpected files in this recovery slot. Inspect it manually.",
                ));
            }
        }
        let manifest = deletion_handle(&slot.join("manifest.json"), false, true)?;
        let path = slot.join("data");
        let data = deletion_handle(&path, true, false)?;
        let mut stored = self.read_manifest(&slot, &data, &manifest)?;
        let tree = inspect_tree(&path, true)?;
        if stored.fingerprint.is_none() {
            stored.fingerprint = Some(tree.fingerprint);
        }
        if stored != *backup || !tree.matches(backup.bytes, backup.fingerprint) {
            return Err(io::Error::other(
                "The stored folder or manifest changed. Nothing was deleted.",
            ));
        }

        // Children precede parents. A new, unreviewed child appearing after
        // preflight makes the directory nonempty, so its deletion fails.
        for file in tree.handles.into_iter().chain([data]) {
            delete_open(file).map_err(|e| io::Error::other(format!(
                "Deletion stopped. Some files may already be gone. Inspect any remaining files at {} before retrying or recovering them manually. {e}",
                path.display()
            )))?;
        }
        delete_open(manifest).and_then(|()| delete_open(slot_handle)).map_err(|e| {
            io::Error::other(format!(
                "The data was deleted, but Windows could not remove the empty slot or its metadata at {}. {e}",
                slot.display()
            ))
        })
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
pub(crate) fn guard_path(path: &Path) -> io::Result<Vec<File>> {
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

pub(crate) fn ensure_directory(path: &Path) -> io::Result<File> {
    match fs::create_dir(path) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => Err(e),
        _ => directory(path, false),
    }
}

fn handle_info(file: &File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle stays open and info is a writable output structure.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

fn identity(file: &File) -> io::Result<Identity> {
    let info = handle_info(file)?;
    Ok(Identity {
        volume: info.dwVolumeSerialNumber,
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
            | u64::from(info.ftCreationTime.dwLowDateTime),
    })
}

fn inspect(path: &Path) -> io::Result<(Identity, Tree)> {
    let _parents = guard_parents(path)?;
    let folder = directory(path, false)?;
    if folder.metadata()?.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0 {
        return Err(io::Error::other("System folder."));
    }
    Ok((identity(&folder)?, inspect_tree(path, false)?))
}

fn deletion_handle(path: &Path, directory: bool, read: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES | if read { FILE_READ_DATA } else { 0 })
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if linked(&meta)
        || meta.is_dir() != directory
        || meta.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0
        || (!directory
            && (!meta.is_file()
                || handle_info(&file)?.nNumberOfLinks != 1
                || meta.file_attributes() & FILE_ATTRIBUTE_READONLY != 0))
    {
        return Err(io::Error::other(
            "Cannot permanently delete linked, protected or unexpected files. Inspect the backup manually.",
        ));
    }
    Ok(file)
}

fn delete_open(file: File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the file stays open through the call, which takes an input
    // FILE_DISPOSITION_INFO. Dropping the handle completes deletion.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            ptr::from_ref(&info).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct Tree {
    bytes: u64,
    fingerprint: [u8; 32],
    handles: Vec<File>,
}

impl Tree {
    fn matches(&self, bytes: u64, fingerprint: Option<[u8; 32]>) -> bool {
        self.bytes == bytes && Some(self.fingerprint) == fingerprint
    }
}

// Hash stable metadata rather than reading the contents of personal files.
// In deletion mode we open and pin every item before deleting anything.
fn inspect_tree(path: &Path, deleting: bool) -> io::Result<Tree> {
    struct Walk {
        remaining: usize,
        digest: Sha256,
        deleting: bool,
        handles: Vec<File>,
    }
    fn visit(path: &Path, walk: &mut Walk, depth: usize) -> io::Result<u64> {
        let mut children = Vec::new();
        for entry in fs::read_dir(path)? {
            if walk.remaining == 0 || depth == 0 {
                return Err(io::Error::other("Folder exceeds the scan limits."));
            }
            walk.remaining -= 1;
            children.push(entry?.file_name());
        }
        children.sort_unstable();
        let mut bytes = 0u64;
        for name in children {
            let text = name.to_string_lossy();
            if text.contains([':', '/', '\\']) || text.ends_with([' ', '.']) {
                return Err(io::Error::other("Ambiguous filename."));
            }
            let child = path.join(&name);
            let attrs = child.symlink_metadata()?;
            if linked(&attrs) {
                return Err(io::Error::other("Folder contains a link or reparse point."));
            }
            let file = if walk.deleting {
                deletion_handle(&child, attrs.is_dir(), false)?
            } else {
                OpenOptions::new()
                    .access_mode(FILE_READ_ATTRIBUTES)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(&child)?
            };
            let meta = file.metadata()?;
            if linked(&meta) || meta.is_dir() != attrs.is_dir() {
                return Err(io::Error::other("Folder changed during inspection."));
            }
            let info = handle_info(&file)?;
            walk.digest.update([depth as u8, meta.is_dir() as u8]);
            for unit in name.encode_wide().chain([0]) {
                walk.digest.update(unit.to_le_bytes());
            }
            walk.digest.update(info.dwVolumeSerialNumber.to_le_bytes());
            walk.digest.update(info.nFileIndexHigh.to_le_bytes());
            walk.digest.update(info.nFileIndexLow.to_le_bytes());
            walk.digest.update(meta.creation_time().to_le_bytes());
            walk.digest.update(meta.last_write_time().to_le_bytes());
            walk.digest.update(meta.len().to_le_bytes());
            let size = if meta.is_dir() {
                visit(&child, walk, depth - 1)?
            } else {
                meta.len()
            };
            bytes = bytes
                .checked_add(size)
                .ok_or_else(|| io::Error::other("Folder too large."))?;
            if walk.deleting {
                walk.handles.push(file);
            }
        }
        Ok(bytes)
    }
    let mut walk = Walk {
        remaining: 100_000,
        digest: Sha256::new(),
        deleting,
        handles: Vec::new(),
    };
    Ok(Tree {
        bytes: visit(path, &mut walk, 64)?,
        fingerprint: walk.digest.finalize().into(),
        handles: walk.handles,
    })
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
    #[ignore = "Local timing benchmark using disposable 1 MiB folders"]
    fn bench_quarantine() {
        use std::time::Instant;

        let payload = vec![0x5a_u8; 32 * 1024];
        for run in 0..(5 + 31) {
            let (_temp, roots, mut app) = Fixture::new();
            app.name = "Benchmark Folder".into();
            let folder = roots.local.join(&app.name);
            fs::create_dir(&folder).unwrap();
            for index in 0..32 {
                fs::write(folder.join(format!("sample-{index:02}.bin")), &payload).unwrap();
            }
            let finding = roots.scan(&app).unwrap().remove(0);
            assert_eq!(finding.path, folder);
            assert_eq!(finding.bytes, 1024 * 1024);

            let start = Instant::now();
            let moved = roots.quarantine(&app, &finding);
            let move_us = start.elapsed().as_micros();
            let backup = moved.unwrap();
            let start = Instant::now();
            let purged = roots.purge(&backup);
            let purge_us = start.elapsed().as_micros();
            purged.unwrap();
            assert!(!roots.vault().join(&backup.id).exists());

            if run >= 5 {
                let i = run - 5;
                println!("UNLATCH_BENCH,folder_move,{i},{move_us}");
                println!("UNLATCH_BENCH,folder_purge,{i},{purge_us}");
            }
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
        assert!(roots.purge(&backup).is_err());
        backup.id = "../forged".into();
        assert!(roots.restore(&backup).is_err());
        assert!(roots.purge(&backup).is_err());
        assert!(slot.join("data/settings/data").is_file());
    }

    #[test]
    fn purge_removes_only_the_selected_slot_and_preserves_reinstalled_data() {
        let (_temp, roots, app) = Fixture::new();
        fs::create_dir_all(roots.roaming.join("Sample App")).unwrap();
        fs::write(roots.roaming.join("Sample App/other"), b"keep").unwrap();
        let findings = roots.scan(&app).unwrap();
        let first = roots.quarantine(&app, &findings[0]).unwrap();
        let other = roots.quarantine(&app, &findings[1]).unwrap();
        fs::create_dir(&first.original).unwrap();
        fs::write(first.original.join("new"), b"reinstalled").unwrap();
        roots.purge(&first).unwrap();
        assert!(!roots.vault().join(&first.id).exists());
        assert!(roots.purge(&first).is_err());
        assert_eq!(
            fs::read(first.original.join("new")).unwrap(),
            b"reinstalled"
        );
        assert_eq!(roots.backups().unwrap(), vec![other.clone()]);
        roots.restore(&other).unwrap();
        assert_eq!(fs::read(other.original.join("other")).unwrap(), b"keep");
    }

    #[test]
    fn purge_rejects_unknown_files_and_equal_size_replacements() {
        let (_temp, roots, app) = Fixture::new();
        let found = roots.scan(&app).unwrap().remove(0);
        let backup = roots.quarantine(&app, &found).unwrap();
        let slot = roots.vault().join(&backup.id);
        let item = slot.join("data/settings/data");
        fs::write(slot.join("unrelated"), b"keep").unwrap();
        assert!(roots.purge(&backup).is_err());
        assert_eq!(fs::read(&item).unwrap(), b"abc");
        assert_eq!(fs::read(slot.join("unrelated")).unwrap(), b"keep");
        fs::remove_file(slot.join("unrelated")).unwrap();
        fs::rename(&item, roots.local.join("previous")).unwrap();
        fs::write(&item, b"xyz").unwrap();
        assert!(roots.purge(&backup).is_err());
        assert_eq!(fs::read(&item).unwrap(), b"xyz");
        assert!(slot.join("manifest.json").is_file());
    }

    #[test]
    fn purge_preflights_hard_links_and_locked_files_before_deleting_anything() {
        let (_temp, roots, app) = Fixture::new();
        fs::write(roots.local.join("Sample App/first"), b"keep").unwrap();
        let found = roots.scan(&app).unwrap().remove(0);
        let backup = roots.quarantine(&app, &found).unwrap();
        let data = roots.vault().join(&backup.id).join("data");
        let item = data.join("settings/data");
        let alias = roots.local.join("outside");
        fs::hard_link(&item, &alias).unwrap();
        assert!(roots.purge(&backup).is_err());
        assert_eq!(fs::read(&alias).unwrap(), b"abc");
        fs::remove_file(alias).unwrap();
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(item)
            .unwrap();
        assert!(roots.purge(&backup).is_err());
        assert_eq!(fs::read(data.join("first")).unwrap(), b"keep");
        drop(lock);
        roots.purge(&backup).unwrap();
    }

    #[test]
    fn older_manifests_are_rechecked_against_the_reviewed_tree() {
        let (_temp, roots, app) = Fixture::new();
        let found = roots.scan(&app).unwrap().remove(0);
        let mut backup = roots.quarantine(&app, &found).unwrap();
        let slot = roots.vault().join(&backup.id);
        backup.fingerprint = None;
        fs::write(
            slot.join("manifest.json"),
            serde_json::to_vec(&backup).unwrap(),
        )
        .unwrap();
        let reviewed = roots.backups().unwrap().remove(0);
        assert!(reviewed.fingerprint.is_some());
        let item = slot.join("data/settings/data");
        fs::rename(&item, roots.local.join("previous")).unwrap();
        fs::write(&item, b"xyz").unwrap();
        assert!(roots.purge(&reviewed).is_err());
        assert_eq!(fs::read(&item).unwrap(), b"xyz");
        let reviewed = roots.backups().unwrap().remove(0);
        roots.purge(&reviewed).unwrap();
        assert!(!slot.exists());
    }
}
