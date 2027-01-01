//! Only exact per-user app folders and a fixed set of direct cache children
//! below known AppData roots are eligible. No arbitrary path quarantine.
//! Quarantine and restore both rename one directory without replacing files.

use crate::inventory::Program;
mod recovery;
mod selective;
pub(crate) use recovery::{RestorePreview, restore_aside, restore_preview};
pub(crate) use selective::FileIndex;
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
    Foundation::GENERIC_WRITE,
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_ATTRIBUTE_SYSTEM, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_RENAME_INFO,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo, FileRenameInfo,
        GetFileInformationByHandle, SetFileInformationByHandle,
    },
    UI::Shell::{CSIDL_APPDATA, CSIDL_LOCAL_APPDATA, SHGetFolderPathW},
};

pub(crate) const CACHES: &[&str] = &["Cache", "Code Cache", "GPUCache", "cache2"];
const CACHE_REASON: &str = "Direct cache inside a matching app folder";

#[derive(Default)]
struct CacheDiscovery {
    found: Vec<Finding>,
    warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum FolderMode {
    #[default]
    KeepData,
    Whole,
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub path: PathBuf,
    pub reason: String,
    pub bytes: u64,
    pub preview: crate::recovery_tools::Preview,
    // Direct children only, never counted as additional whole folders.
    pub(crate) caches: Vec<Finding>,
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
    // Omitted for older manifests so their checksum context stays identical.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<u64>,
    pub bytes: u64,
    publisher: String,
    identity: Identity,
    // Manifests written by 0.1 have no fingerprint. Take a fresh snapshot
    // when listing them, so the confirmation binds to what was reviewed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fingerprint: Option<[u8; 32]>,
    // New slots store a Windows user-bound content checksum. This covers
    // every regular file's default stream, and binds it to the manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sealed_hash: Option<Vec<u8>>,
}

impl Backup {
    fn hash_context(&self) -> io::Result<String> {
        let mut record = self.clone();
        record.sealed_hash = None;
        Ok(format!(
            "Unlatch.Folder.v1/{:x}",
            Sha256::digest(serde_json::to_vec(&record)?)
        ))
    }

    fn content_hash(&self) -> io::Result<Option<[u8; 32]>> {
        match self.sealed_hash.as_deref() {
            Some(bytes) if self.fingerprint.is_some() => {
                let bytes = crate::registry::vault::crypt(&self.hash_context()?, bytes, false)
                    .map_err(|_| io::Error::other("The checksum or Windows user changed."))?;
                Ok(Some(bytes.try_into().map_err(|_| {
                    io::Error::other("Invalid folder checksum.")
                })?))
            }
            // Previous versions used unprefixed nanosecond timestamps.
            None if self.id.starts_with("00000000") => Ok(None),
            _ => Err(io::Error::other("Missing folder integrity data.")),
        }
    }

    pub(crate) fn has_checksum(&self) -> bool {
        self.sealed_hash.is_some()
    }
}

#[cfg(any(test, feature = "preview"))]
pub fn sample_backup() -> Backup {
    Backup {
        id: "preview".into(),
        session: None,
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
        sealed_hash: None,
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

#[cfg(any(test, feature = "preview"))]
pub fn sample_finding() -> Finding {
    let sample = sample_backup();
    Finding {
        path: sample.original,
        reason: "Matches application name".into(),
        bytes: sample.bytes,
        preview: crate::recovery_tools::Preview::sample(),
        caches: vec![],
        identity: sample.identity,
        fingerprint: [0; 32],
    }
}

#[cfg(feature = "preview")]
pub(crate) fn sample_with_cache() -> Finding {
    let mut parent = sample_finding();
    let mut cache = parent.clone();
    cache.path.push("Cache");
    cache.reason = "Direct cache inside a matching app folder".into();
    cache.bytes = 36 * 1024 * 1024;
    cache.preview = Default::default();
    cache
        .preview
        .observe(Path::new("render-tiles.bin"), false, cache.bytes);
    parent.caches.push(cache);
    parent
}

pub fn scan_with_warnings(app: &Program) -> Result<(Vec<Finding>, Vec<String>), String> {
    Roots::current()
        .map(|roots| roots.scan(app))
        .map_err(|e| e.to_string())
}

/// Deep Scan may request a single additional folder. Eligibility and tree
/// identity are checked again before the confirmed move and at recovery.
pub(crate) fn review_folder(app: &Program, path: &Path) -> Result<Finding, String> {
    Roots::current()
        .and_then(|roots| roots.review(app, path))
        .map_err(|e| e.to_string())
}

pub fn quarantine(app: &Program, finding: &Finding) -> Result<Backup, String> {
    let prefs = crate::exclusions::current()?;
    crate::exclusions::check(prefs.excludes_path(&finding.path) || prefs.protected(app))?;
    Roots::current()
        .and_then(|roots| roots.quarantine(app, finding))
        .map_err(|e| e.to_string())
}

/// The ordinary scan never moves a Programs folder. Check the selected scope
/// again at execution time, independently of the view and its selection.
pub(crate) fn move_leftover(
    app: &Program,
    finding: &Finding,
    mode: FolderMode,
) -> Result<Backup, String> {
    let prefs = crate::exclusions::current()?;
    crate::exclusions::check(prefs.excludes_path(&finding.path) || prefs.protected(app))?;
    Roots::current()
        .and_then(|roots| roots.move_leftover(app, finding, mode))
        .map_err(|e| e.to_string())
}

pub fn backups_with_warnings() -> Result<(Vec<Backup>, Vec<String>), String> {
    Roots::current()
        .and_then(|roots| roots.backups())
        .map_err(|e| e.to_string())
}

/// Re-read the vault rather than trusting the previous list. This never
/// requests delete access, resumes interrupted actions or rewrites manifests.
pub(crate) fn verify_backups() -> Result<(Vec<Backup>, Vec<String>), String> {
    Roots::current()
        .and_then(|roots| roots.list_backups(true))
        .map_err(|e| e.to_string())
}

pub fn show_storage() -> Result<(), String> {
    let path = Roots::current().map_err(|e| e.to_string())?.vault();
    show_storage_folder(&path)
}

pub(crate) fn show_storage_folder(path: &Path) -> Result<(), String> {
    let _guard = guard_path(path).map_err(|e| e.to_string())?;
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
    crate::exclusions::check(crate::exclusions::current()?.excludes_path(&backup.original))?;
    Roots::current()
        .and_then(|roots| roots.purge(backup))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
thread_local! {
    static TEST_PROFILE: std::cell::OnceCell<PathBuf> = const { std::cell::OnceCell::new() };
    static FILE_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn set_test_profile(profile: PathBuf) {
    TEST_PROFILE.with(|cell| cell.set(profile).expect("Test profile already set"));
}

pub(crate) fn known_folder(csidl: u32) -> io::Result<PathBuf> {
    #[cfg(test)]
    if let Some(profile) = TEST_PROFILE.with(|cell| cell.get().cloned()) {
        return Ok(profile.join(if csidl == CSIDL_LOCAL_APPDATA {
            "Local"
        } else {
            "Roaming"
        }));
    }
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
    ordinary_stem(name)
}

fn ordinary_stem(name: &str) -> bool {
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

    fn validate(
        &self,
        app: &str,
        publisher: &str,
        path: &Path,
        extended: bool,
    ) -> io::Result<&'static str> {
        let candidates = self.candidates(app, publisher);
        for (valid, reason) in &candidates {
            if valid.as_os_str() == path.as_os_str() {
                return Ok(reason);
            }
            // Compare the reconstructed OS string so normalization cannot
            // silently introduce a "." segment or ambiguous trailing slash.
            if extended
                && let Some(leaf) = path.file_name().and_then(|name| name.to_str())
                && CACHES.iter().any(|name| name.eq_ignore_ascii_case(leaf))
                && valid.join(leaf).as_os_str() == path.as_os_str()
            {
                return Ok(CACHE_REASON);
            }
        }
        if extended
            && !candidates.is_empty()
            && self
                .local
                .join("Programs")
                .join(app_folder(app))
                .as_os_str()
                == path.as_os_str()
        {
            return Ok("Matches per-user installation folder");
        }
        Err(io::Error::other("This is not an eligible AppData folder."))
    }

    fn review(&self, app: &Program, path: &Path) -> io::Result<Finding> {
        self.review_with(app, path, None)
    }

    fn review_with(
        &self,
        app: &Program,
        path: &Path,
        discovery: Option<&mut CacheDiscovery>,
    ) -> io::Result<Finding> {
        let reason = self.validate(&app.name, &app.publisher, path, true)?;
        let mut preview = crate::recovery_tools::Preview::default();
        let (identity, tree) = inspect(path, &mut preview, discovery)?;
        Ok(Finding {
            path: path.to_owned(),
            reason: reason.to_owned(),
            bytes: tree.bytes,
            preview,
            caches: vec![],
            identity,
            fingerprint: tree.fingerprint,
        })
    }

    fn scan(&self, app: &Program) -> (Vec<Finding>, Vec<String>) {
        let mut result = vec![];
        let mut warnings = vec![];
        let candidates = self.candidates(&app.name, &app.publisher);
        if candidates.is_empty() {
            warnings
                .push("Skipped AppData. The app name is shared or unsafe as a folder name.".into());
        }
        for (path, _) in candidates {
            let mut discovery = CacheDiscovery::default();
            match self.review_with(app, &path, Some(&mut discovery)) {
                Ok(mut whole) => {
                    whole.caches = discovery.found;
                    warnings.extend(discovery.warnings);
                    result.push(whole);
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => warnings.push(format!("Skipped {}. {e}", path.display())),
            }
        }
        (result, warnings)
    }

    fn move_leftover(
        &self,
        app: &Program,
        finding: &Finding,
        mode: FolderMode,
    ) -> io::Result<Backup> {
        let path = &finding.path;
        match mode {
            FolderMode::Whole => {
                self.validate(&app.name, &app.publisher, path, false)?;
            }
            FolderMode::KeepData => {
                let parent = path
                    .parent()
                    .ok_or_else(|| io::Error::other("Missing app folder."))?;
                self.validate(&app.name, &app.publisher, parent, false)?;
                if !path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| {
                        CACHES
                            .iter()
                            .any(|candidate| candidate.eq_ignore_ascii_case(name))
                            && parent.join(name).as_os_str() == path.as_os_str()
                    })
                {
                    return Err(io::Error::other(
                        "Keep my data allows direct cache folders only.",
                    ));
                }
                let current = self.review(app, path)?;
                if current.preview.personal_data() || finding.preview.personal_data() {
                    return Err(io::Error::other(
                        "Possible personal data. The cache was kept.",
                    ));
                }
                if current.identity != finding.identity
                    || current.fingerprint != finding.fingerprint
                {
                    return Err(io::Error::other("The cache changed. Scan again."));
                }
            }
        }
        self.quarantine(app, finding)
    }

    fn vault(&self) -> PathBuf {
        self.local.join("Unlatch").join("Quarantine")
    }

    fn quarantine(&self, app: &Program, finding: &Finding) -> io::Result<Backup> {
        self.quarantine_with(app, finding, move_folder)
    }

    fn quarantine_with(
        &self,
        app: &Program,
        finding: &Finding,
        rename: impl FnOnce(&File, &Path) -> io::Result<()>,
    ) -> io::Result<Backup> {
        let path = &finding.path;
        self.validate(&app.name, &app.publisher, path, true)?;
        let _parents = guard_parents(path)?;
        let source = directory(path, true)?;
        if identity(&source)? != finding.identity {
            return Err(io::Error::other("The folder changed. Run a new scan."));
        }
        let snapshot = hash_tree(path, false)?;
        if !snapshot.matches(finding.bytes, Some(finding.fingerprint)) {
            return Err(io::Error::other("The folder changed. Run a new scan."));
        }

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?;
        let mut backup = Backup {
            id: format!("a8{:030x}", now.as_nanos()),
            app: app.name.clone(),
            publisher: app.publisher.clone(),
            original: path.clone(),
            created: now.as_secs(),
            session: Some(crate::recovery_tools::current_session()),
            bytes: finding.bytes,
            identity: finding.identity.clone(),
            fingerprint: Some(finding.fingerprint),
            sealed_hash: None,
        };
        backup.sealed_hash = Some(crate::registry::vault::crypt(
            &backup.hash_context()?,
            &snapshot.content,
            true,
        )?);
        if backup.content_hash()? != Some(snapshot.content) {
            return Err(io::Error::other(
                "Could not verify the folder checksum. The original was kept.",
            ));
        }
        let manifest = serde_json::to_vec_pretty(&backup)?;
        if manifest.len() > MANIFEST_LIMIT as usize {
            return Err(io::Error::other("Backup metadata exceeds the size limit."));
        }

        let vault = self.vault();
        let _local = guard_path(&self.local)?;
        let _app_dir = ensure_directory(&self.local.join("Unlatch"))?;
        let vault_guard = ensure_directory(&vault)?;
        if identity(&vault_guard)?.volume != finding.identity.volume {
            return Err(io::Error::other(
                "Quarantine requires the same volume as Local AppData. The original folder was kept.",
            ));
        }
        let slot = vault.join(&backup.id);
        fs::create_dir(&slot)?;
        // Windows opens the destination directory for writing during rename.
        // Pin its identity without denying that write or allowing another rename.
        let slot_handle = directory(&slot, true)?;
        // Persist recovery metadata first. An interrupted move leaves the data
        // in its original location or in a fully described backup.
        let mut file = match OpenOptions::new()
            .write(true)
            .access_mode(GENERIC_WRITE | DELETE)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(slot.join("manifest.json"))
        {
            Ok(file) => file,
            Err(e) => {
                // Windows only permits deleting the newly created slot if empty.
                let _ = delete_open(slot_handle);
                return Err(e);
            }
        };
        let result = file
            .write_all(&manifest)
            .and_then(|_| file.sync_all())
            .and_then(|_| rename(&source, &slot.join("data")));
        if let Err(error) = result {
            if let Err(reason) = discard_unmoved_slot(&backup, &slot, slot_handle, file) {
                return Err(io::Error::other(format!(
                    "{error} Check {} in Recovery before retrying. {reason}",
                    slot.display()
                )));
            }
            return Err(error);
        }
        Ok(backup)
    }

    // Reading Recovery never requests deletion rights or resumes an action.
    fn read_backup(
        &self,
        slot: &Path,
        warnings: &mut Vec<String>,
        verify_contents: bool,
    ) -> io::Result<Option<Backup>> {
        let _slot = directory(slot, false)?;
        let interrupted = pending(slot)?;
        if let Some(operation) = interrupted {
            let detail = match operation {
                Operation::Restore => {
                    "Check the original location first. Files may already be restored.".to_owned()
                }
                Operation::RestoreAside => format!("Files may already be restored to {}.", self.restored_folder(&slot.file_name().unwrap_or_default().to_string_lossy()).display()),
                Operation::Purge => {
                    "Permanent deletion may be partial. Copy any remaining files before further cleanup.".to_owned()
                }
            };
            warnings.push(format!(
                "Interrupted {} at {}. {detail} No operation was resumed.",
                operation.name(),
                slot.display()
            ));
        }
        if !slot_has_data(slot)? {
            return Ok(None);
        }
        let path = slot.join("data");
        let data = directory(&path, false)?;
        let file = read_only_handle(&slot.join("manifest.json"))?;
        let mut backup = self.read_manifest(slot, &data, &file)?;
        let tree = if interrupted.is_some() || (verify_contents && backup.has_checksum()) {
            let tree = hash_tree(&path, false)?;
            if backup
                .content_hash()?
                .is_some_and(|hash| hash != tree.content)
            {
                return Err(io::Error::other(format!(
                    "SHA-256 mismatch for {}. The backup was left untouched.",
                    backup.original.display()
                )));
            }
            tree
        } else {
            inspect_tree(&path, false)?
        };
        if backup.fingerprint.is_none() {
            backup.fingerprint = Some(tree.fingerprint);
        }
        if !tree.matches(backup.bytes, backup.fingerprint) {
            return Err(io::Error::other(
                "The saved folder changed after quarantine.",
            ));
        }
        Ok(Some(backup))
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
        self.validate(
            &backup.app,
            &backup.publisher,
            &backup.original,
            backup.has_checksum(),
        )?;
        backup.content_hash()?;
        Ok(backup)
    }

    fn backups(&self) -> io::Result<(Vec<Backup>, Vec<String>)> {
        self.list_backups(false)
    }

    fn list_backups(&self, verify_contents: bool) -> io::Result<(Vec<Backup>, Vec<String>)> {
        let vault = self.vault();
        let _guard = match guard_path(&vault) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((vec![], vec![])),
            guard => guard?,
        };
        let mut result = vec![];
        let mut warnings = vec![];
        for entry in fs::read_dir(&vault)? {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    warnings.push(format!(
                        "Could not read an entry in {}. {e}",
                        vault.display()
                    ));
                    continue;
                }
            };
            let path = entry.path();
            if !valid_id(&entry.file_name().to_string_lossy()) {
                if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
                    warnings.push(format!(
                        "Unrecognized folder {}. Inspect it with Open storage.",
                        path.display()
                    ));
                }
                continue;
            }
            match self.read_backup(&path, &mut warnings, verify_contents) {
                Ok(Some(backup)) => result.push(backup),
                Ok(None) => warnings.push(format!(
                    "Incomplete quarantine at {}. Missing data folder. Check the original folder and inspect the metadata with Open storage.",
                    path.display()
                )),
                Err(e) => warnings.push(format!(
                    "Unverified backup at {}. {e} Inspect it with Open storage.",
                    path.display()
                )),
            }
        }
        result.sort_by(|a, b| b.id.cmp(&a.id));
        Ok((result, warnings))
    }

    fn restore(&self, backup: &Backup) -> io::Result<()> {
        self.restore_to(backup, None)
    }

    fn restore_to(&self, backup: &Backup, alternate: Option<&Path>) -> io::Result<()> {
        if !valid_id(&backup.id) {
            return Err(io::Error::other("Invalid backup ID."));
        }
        let destination = match alternate {
            None => &backup.original,
            Some(path) if self.restored_folder(&backup.id).as_os_str() == path.as_os_str() => path,
            Some(_) => {
                return Err(io::Error::other(
                    "The recovery destination changed. Review this backup again.",
                ));
            }
        };
        let slot = self.vault().join(&backup.id);
        let slot_guard = guard_path(&slot)?;
        self.validate(
            &backup.app,
            &backup.publisher,
            &backup.original,
            backup.has_checksum(),
        )?;
        if !slot_has_data(&slot)? {
            return Err(io::Error::other("Missing data folder."));
        }
        let path = slot.join("data");
        let source = directory(&path, true)?;
        let manifest = deletion_handle(&slot.join("manifest.json"), false, true)?;
        let before = self.preflight(&slot, backup, &source, &manifest, false, None)?;

        // Recreate only validated descendants, never an AppData root.
        let parent = destination
            .parent()
            .ok_or_else(|| io::Error::other("Missing parent directory."))?;
        let root = [&self.local, &self.roaming]
            .into_iter()
            .find(|p| parent.starts_with(p))
            .ok_or_else(|| io::Error::other("Invalid AppData root."))?;
        let mut parents = guard_path(root)?;
        let mut current = root.clone();
        for component in parent
            .strip_prefix(root)
            .map_err(io::Error::other)?
            .components()
        {
            let Component::Normal(leaf) = component else {
                return Err(io::Error::other("Unexpected restore parent."));
            };
            current.push(leaf);
            parents.push(ensure_directory(&current)?);
        }
        recovery::require_absent(destination)?;
        let marker = begin(
            &slot,
            if alternate.is_some() {
                Operation::RestoreAside
            } else {
                Operation::Restore
            },
        )?;
        move_folder(&source, destination)?;
        // Never silently undo an uncertain move. A crash leaves a durable
        // operation marker and the manifest. The next load reports both.
        let after = hash_tree(destination, false).map_err(|e| {
            io::Error::other(format!(
                "Moved to {}, but could not verify the restored files. {e}",
                destination.display()
            ))
        })?;
        if identity(&source)? != backup.identity
            || !after.matches(backup.bytes, backup.fingerprint)
            || before.content != after.content
        {
            return Err(io::Error::other(format!(
                "Moved to {}, but the restored files changed. Recovery metadata was kept.",
                destination.display()
            )));
        }
        delete_open(marker).and_then(|_| delete_open(manifest)).map_err(|e| {
            io::Error::other(format!("Files were restored to {}, but Windows could not remove the recovery metadata. {e}", destination.display()))
        })?;
        drop(slot_guard);
        let _ = fs::remove_dir(slot);
        Ok(())
    }

    fn preflight(
        &self,
        slot: &Path,
        backup: &Backup,
        data: &File,
        manifest: &File,
        deleting: bool,
        preview: Option<Observation<'_>>,
    ) -> io::Result<Tree> {
        let mut stored = self.read_manifest(slot, data, manifest)?;
        let tree = walk_tree(&slot.join("data"), deleting, true, preview, None)?;
        if stored.fingerprint.is_none() {
            stored.fingerprint = Some(tree.fingerprint);
        }
        if stored != *backup
            || !tree.matches(backup.bytes, backup.fingerprint)
            || stored
                .content_hash()?
                .is_some_and(|saved| saved != tree.content)
        {
            return Err(io::Error::other(
                "The saved folder or manifest changed. Nothing was moved or deleted.",
            ));
        }
        Ok(tree)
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
        if !slot_has_data(&slot)? {
            return Err(io::Error::other("Missing data folder."));
        }
        let manifest = deletion_handle(&slot.join("manifest.json"), false, true)?;
        let path = slot.join("data");
        let data = deletion_handle(&path, true, false)?;
        let tree = self.preflight(&slot, backup, &data, &manifest, true, None)?;
        let marker = begin(&slot, Operation::Purge)?;

        // Children precede parents. A new, unreviewed child appearing after
        // preflight makes the directory nonempty, so its deletion fails.
        for file in tree.handles.into_iter().chain([data]) {
            delete_open(file).map_err(|e| io::Error::other(format!(
                "Deletion stopped. Some files may already be gone. Inspect any remaining files at {} before retrying or recovering them manually. {e}",
                path.display()
            )))?;
        }
        delete_open(marker).and_then(|()| delete_open(manifest)).and_then(|()| delete_open(slot_handle)).map_err(|e| {
            io::Error::other(format!(
                "The data was deleted, but Windows could not remove the empty slot or its metadata at {}. {e}",
                slot.display()
            ))
        })
    }
}

const MANIFEST_LIMIT: u64 = 64 * 1024;

#[derive(Clone, Copy)]
enum Operation {
    Restore,
    RestoreAside,
    Purge,
}

impl Operation {
    fn name(self) -> &'static str {
        match self {
            Self::Restore => "restore",
            Self::RestoreAside => "restore-aside",
            Self::Purge => "purge",
        }
    }
}

// A journal entry records intent, never executable instructions or paths.
// A retry can replace one exact, validated marker after fresh confirmation.
fn read_marker(slot: &Path, file: &File) -> io::Result<Operation> {
    let mut body = Vec::new();
    file.take(64).read_to_end(&mut body)?;
    [
        Operation::Purge,
        Operation::Restore,
        Operation::RestoreAside,
    ]
    .into_iter()
    .find(|operation| marker_bytes(slot, *operation).as_bytes() == body)
    .ok_or_else(|| io::Error::other("Unrecognized interruption marker."))
}

fn marker_bytes(slot: &Path, operation: Operation) -> String {
    format!(
        "Unlatch/1/{}/{}",
        slot.file_name().unwrap_or_default().to_string_lossy(),
        operation.name()
    )
}

fn pending(slot: &Path) -> io::Result<Option<Operation>> {
    match read_only_handle(&slot.join("pending")) {
        Ok(file) => read_marker(slot, &file).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn begin(slot: &Path, operation: Operation) -> io::Result<File> {
    let path = slot.join("pending");
    match deletion_handle(&path, false, true) {
        Ok(file) => {
            read_marker(slot, &file)?;
            delete_open(file)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let mut marker = OpenOptions::new()
        .access_mode(GENERIC_WRITE | DELETE)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if let Err(e) = marker
        .write_all(marker_bytes(slot, operation).as_bytes())
        .and_then(|()| marker.sync_all())
    {
        let _ = delete_open(marker);
        return Err(e);
    }
    Ok(marker)
}

// Only roll back the slot created by this call. The source and its parents
// are still pinned. A successful rename followed by an error must keep its
// manifest, as must an unexpected or unreadable slot.
fn discard_unmoved_slot(
    backup: &Backup,
    slot: &Path,
    slot_handle: File,
    manifest: File,
) -> io::Result<()> {
    let original = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        // The pinned source handle already holds DELETE access.
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&backup.original)?;
    if identity(&original)? != backup.identity
        || slot_has_data(slot)?
        || pending(slot)?.is_some()
        || handle_info(&manifest)?.nNumberOfLinks != 1
    {
        return Err(io::Error::other(
            "Could not confirm that the move was cancelled.",
        ));
    }
    delete_open(manifest)?;
    delete_open(slot_handle)
}

// Only an ordinary manifest on its own is a metadata-only entry. Recovery
// reports it without ever treating it as restorable or erasing it on read.
fn slot_has_data(slot: &Path) -> io::Result<bool> {
    let mut manifest = false;
    let mut data = false;
    for item in fs::read_dir(slot)? {
        let item = item?;
        let name = item.file_name();
        if name == "manifest.json" && item.file_type()?.is_file() {
            manifest = true;
        } else if name == "pending" && item.file_type()?.is_file() {
            pending(slot)?;
        } else if name == "data" {
            data = true;
        } else {
            return Err(io::Error::other("Unexpected files in this recovery slot."));
        }
    }
    if !manifest {
        return Err(io::Error::other("Missing manifest.json."));
    }
    Ok(data)
}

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
    if linked(&meta) {
        return Err(io::Error::other(
            "The path contains a link or reparse point.",
        ));
    }
    if !meta.is_dir() || (movable && meta.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0) {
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
    Ok(file_identity(&handle_info(file)?))
}

fn file_identity(info: &BY_HANDLE_FILE_INFORMATION) -> Identity {
    Identity {
        volume: info.dwVolumeSerialNumber,
        index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
            | u64::from(info.ftCreationTime.dwLowDateTime),
    }
}

fn inspect(
    path: &Path,
    preview: &mut crate::recovery_tools::Preview,
    discovery: Option<&mut CacheDiscovery>,
) -> io::Result<(Identity, Tree)> {
    let _parents = guard_parents(path)?;
    let folder = directory(path, false)?;
    if folder.metadata()?.file_attributes() & FILE_ATTRIBUTE_SYSTEM != 0 {
        return Err(io::Error::other("System folder."));
    }
    // Only missing candidate folders are expected. Once a folder has been
    // opened, a disappearing child means the scan did not finish.
    let tree = walk_tree(
        path,
        false,
        false,
        Some(Observation::Sample(preview)),
        discovery,
    )
    .map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            io::Error::other("An item disappeared during inspection. Scan again.")
        } else {
            e
        }
    })?;
    Ok((identity(&folder)?, tree))
}

pub(crate) fn deletion_handle(path: &Path, directory: bool, read: bool) -> io::Result<File> {
    checked_handle(
        path,
        directory,
        DELETE | if read { FILE_READ_DATA } else { 0 },
    )
}

pub(crate) fn read_only_handle(path: &Path) -> io::Result<File> {
    checked_handle(path, false, FILE_READ_DATA)
}

fn checked_handle(path: &Path, directory: bool, access: u32) -> io::Result<File> {
    let deleting = access & DELETE != 0;
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | access)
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
                || (deleting && meta.file_attributes() & FILE_ATTRIBUTE_READONLY != 0)))
    {
        return Err(io::Error::other(if deleting {
            "Cannot permanently delete linked, protected or unexpected files. Inspect the backup manually."
        } else {
            "Cannot read a linked, protected or unexpected file."
        }));
    }
    Ok(file)
}

pub(crate) fn delete_open(file: File) -> io::Result<()> {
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
    content: [u8; 32],
    handles: Vec<File>,
}

impl Tree {
    fn matches(&self, bytes: u64, fingerprint: Option<[u8; 32]>) -> bool {
        self.bytes == bytes && Some(self.fingerprint) == fingerprint
    }
}

// Discovery and ordinary listings only read metadata. Verification and
// confirmed operations use a stable read handle per regular file.
fn inspect_tree(path: &Path, deleting: bool) -> io::Result<Tree> {
    walk_tree(path, deleting, false, None, None)
}

fn hash_tree(path: &Path, deleting: bool) -> io::Result<Tree> {
    walk_tree(path, deleting, true, None, None)
}

fn hash_file(mut file: &File, len: u64, buffer: &mut [u8]) -> io::Result<[u8; 32]> {
    let mut digest = Sha256::new();
    let mut remaining = len;
    while remaining > 0 {
        let n = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..n])?;
        digest.update(&buffer[..n]);
        remaining -= n as u64;
    }
    if file.read(&mut [0])? != 0 {
        return Err(io::Error::other("File changed while reading."));
    }
    Ok(digest.finalize().into())
}

enum Observation<'a> {
    Sample(&'a mut crate::recovery_tools::Preview),
    Files(&'a mut FileIndex),
}

fn walk_tree(
    path: &Path,
    deleting: bool,
    hashing: bool,
    preview: Option<Observation<'_>>,
    discovery: Option<&mut CacheDiscovery>,
) -> io::Result<Tree> {
    struct Walk<'a> {
        root: &'a Path,
        preview: Option<Observation<'a>>,
        discovery: Option<&'a mut CacheDiscovery>,
        remaining: usize,
        digest: Sha256,
        content: Sha256,
        buffer: Option<Vec<u8>>,
        deleting: bool,
        handles: Vec<File>,
    }
    #[derive(Default)]
    struct Cache {
        preview: crate::recovery_tools::Preview,
        digest: Sha256,
    }

    fn visit(
        path: &Path,
        walk: &mut Walk<'_>,
        depth: usize,
        mut cache: Option<&mut Cache>,
    ) -> io::Result<u64> {
        let mut children = Vec::new();
        for entry in fs::read_dir(path)? {
            if walk.remaining == 0 || depth == 0 {
                return Err(io::Error::other(
                    "Folder exceeds the scan limit of 100,000 items or 64 levels.",
                ));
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
            #[cfg(test)]
            if !attrs.is_dir() {
                FILE_VISITS.with(|n| n.set(n.get() + 1));
            }
            if linked(&attrs) {
                return Err(io::Error::other("Folder contains a link or reparse point."));
            }
            let read = walk.buffer.is_some() && !attrs.is_dir();
            let file = if walk.deleting {
                deletion_handle(&child, attrs.is_dir(), read)?
            } else if read {
                read_only_handle(&child)?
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
            // Discovery uses only metadata and never opens a displayed name.
            if let Some(Observation::Sample(preview)) = &mut walk.preview {
                let relative = child.strip_prefix(walk.root).map_err(io::Error::other)?;
                preview.observe(relative, meta.is_dir(), meta.len());
            }
            let fingerprint = |digest: &mut Sha256, level: usize| {
                digest.update([level as u8, meta.is_dir() as u8]);
                for unit in name.encode_wide().chain([0]) {
                    digest.update(unit.to_le_bytes());
                }
                digest.update(info.dwVolumeSerialNumber.to_le_bytes());
                digest.update(info.nFileIndexHigh.to_le_bytes());
                digest.update(info.nFileIndexLow.to_le_bytes());
                digest.update(meta.creation_time().to_le_bytes());
                digest.update(meta.last_write_time().to_le_bytes());
                digest.update(meta.len().to_le_bytes());
            };
            fingerprint(&mut walk.digest, depth);
            // Same handles and metadata as the parent walk. The cache tree
            // starts one level lower, so its standalone depth is one higher.
            if let Some(summary) = cache.as_deref_mut() {
                fingerprint(&mut summary.digest, depth + 1);
                let relative = child.strip_prefix(walk.root).map_err(io::Error::other)?;
                let mut parts = relative.components();
                parts.next();
                summary
                    .preview
                    .observe(parts.as_path(), meta.is_dir(), meta.len());
            }
            let direct = depth == 64
                && walk.discovery.is_some()
                && CACHES
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(&text));
            let mut summary = None;
            if direct {
                if meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_SYSTEM == 0 {
                    summary = Some(Cache::default());
                } else if let Some(discovery) = &mut walk.discovery {
                    discovery.warnings.push(format!(
                        "Skipped {}. Expected an ordinary cache folder.",
                        child.display()
                    ));
                }
            }
            let size = if meta.is_dir() {
                visit(
                    &child,
                    walk,
                    depth - 1,
                    summary.as_mut().or(cache.as_deref_mut()),
                )?
            } else {
                if let Some(buffer) = &mut walk.buffer {
                    // Ordered, fixed-size hashes have an unambiguous boundary.
                    // The separately checked fingerprint binds names, IDs,
                    // relative tree shape, lengths and timestamps.
                    let digest = hash_file(&file, meta.len(), buffer)?;
                    walk.content.update(digest);
                    if let Some(Observation::Files(index)) = &mut walk.preview {
                        let relative = child.strip_prefix(walk.root).map_err(io::Error::other)?;
                        index.observe(relative, meta.len(), digest)?;
                    }
                }
                meta.len()
            };
            if let (Some(summary), Some(discovery)) = (summary, &mut walk.discovery) {
                discovery.found.push(Finding {
                    path: child,
                    reason: CACHE_REASON.to_owned(),
                    bytes: size,
                    preview: summary.preview,
                    caches: vec![],
                    identity: file_identity(&info),
                    fingerprint: summary.digest.finalize().into(),
                });
            }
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
        root: path,
        preview,
        discovery,
        remaining: 100_000,
        digest: Sha256::new(),
        content: Sha256::new(),
        buffer: hashing.then(|| vec![0; 64 * 1024]),
        deleting,
        handles: Vec::new(),
    };
    Ok(Tree {
        bytes: visit(path, &mut walk, 64, None)?,
        fingerprint: walk.digest.finalize().into(),
        content: walk.content.finalize().into(),
        handles: walk.handles,
    })
}

// Folder moves never overwrite, even if a target appears mid-move.
fn move_folder(source: &File, destination: &Path) -> io::Result<()> {
    rename_handle(source, destination, false)
}

// Rename the open object itself, never whatever currently occupies a path.
pub(crate) fn rename_handle(source: &File, destination: &Path, replace: bool) -> io::Result<()> {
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
        (*info).Anonymous.ReplaceIfExists = replace;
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
mod accuracy;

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

    fn scan_clean(roots: &Roots, app: &Program) -> Vec<Finding> {
        let (found, warnings) = roots.scan(app);
        assert!(warnings.is_empty(), "{warnings:?}");
        found
    }

    fn verified_backups(roots: &Roots) -> Vec<Backup> {
        let (backups, warnings) = roots.backups().unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        backups
    }

    #[test]
    fn cache_discovery_reads_metadata_once_and_preserves_standalone_checks() {
        let (_temp, roots, mut app) = Fixture::new();
        app.name = "Cache Fixture".into();
        let base = roots.local.join(&app.name);
        let cache = base.join("cAcHe");
        for n in 0..20 {
            let folder = cache.join(format!("sub{n}"));
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("review010.bin"), b"abc").unwrap();
        }
        FILE_VISITS.with(|n| n.set(0));
        let parent = scan_clean(&roots, &app).remove(0);
        assert_eq!(FILE_VISITS.with(|n| n.get()), 20);
        assert_eq!(parent.caches.len(), 1);
        let candidate = &parent.caches[0];
        assert_eq!(candidate.path, cache);
        assert_eq!(candidate.bytes, 60);
        assert_eq!(parent.bytes, 60);
        for entry in [&parent, candidate] {
            let check = roots.review(&app, &entry.path).unwrap();
            assert_eq!(entry.identity, check.identity);
            assert_eq!(entry.fingerprint, check.fingerprint);
            assert_eq!(entry.preview, check.preview);
        }
        let backup = roots
            .move_leftover(&app, candidate, FolderMode::KeepData)
            .unwrap();
        roots.restore(&backup).unwrap();
        assert_eq!(fs::read(cache.join("sub12/review010.bin")).unwrap(), b"abc");
    }

    #[test]
    fn ordinary_keep_data_moves_only_clean_direct_caches_and_restores_them() {
        let (_temp, roots, app) = Fixture::new();
        let base = roots.local.join(&app.name);
        let cache = base.join("Code Cache");
        let saves = base.join("GPUCache");
        for path in [&cache, &saves, &base.join("Nested").join("Cache")] {
            fs::create_dir_all(path).unwrap();
            fs::write(path.join("entry.bin"), b"cache").unwrap();
        }
        fs::write(saves.join("slot.sav"), b"game save").unwrap();
        let parent = scan_clean(&roots, &app).remove(0);
        assert_eq!(parent.caches.len(), 2);
        let [clean, hinted] = parent.caches.as_slice() else {
            unreachable!()
        };
        assert_eq!(clean.path, cache);
        assert_eq!(hinted.path, saves);
        assert!(hinted.preview.personal_data());
        for disallowed in [&parent, hinted] {
            assert!(
                roots
                    .move_leftover(&app, disallowed, FolderMode::KeepData)
                    .is_err()
            );
        }
        assert!(roots.move_leftover(&app, clean, FolderMode::Whole).is_err());
        assert!(!roots.vault().exists());
        let backup = roots
            .move_leftover(&app, clean, FolderMode::KeepData)
            .unwrap();
        assert!(!cache.exists());
        assert_eq!(fs::read(saves.join("slot.sav")).unwrap(), b"game save");
        assert_eq!(fs::read(base.join("settings/data")).unwrap(), b"abc");
        assert!(base.join("Nested/Cache/entry.bin").is_file());
        roots.restore(&backup).unwrap();
        assert_eq!(fs::read(cache.join("entry.bin")).unwrap(), b"cache");
    }

    #[test]
    fn ordinary_keep_data_rechecks_cache_contents_before_moving() {
        let (_temp, roots, app) = Fixture::new();
        let path = roots
            .roaming
            .join(&app.publisher)
            .join(&app.name)
            .join("cache2");
        fs::create_dir_all(&path).unwrap();
        let mut found = scan_clean(&roots, &app);
        let cache = found.pop().unwrap().caches.pop().unwrap();
        assert_eq!(cache.path, path);
        fs::write(path.join("settings.json"), b"user settings").unwrap();
        assert!(
            roots
                .move_leftover(&app, &cache, FolderMode::KeepData)
                .is_err()
        );
        fs::rename(path.join("settings.json"), path.join("unknown.bin")).unwrap();
        assert!(
            roots
                .move_leftover(&app, &cache, FolderMode::KeepData)
                .is_err()
        );
        assert!(path.join("unknown.bin").is_file());
        assert!(!roots.vault().exists());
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
            let finding = scan_clean(&roots, &app).remove(0);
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
    fn preview_uses_the_same_tree_and_never_includes_file_contents() {
        let (_temp, roots, app) = Fixture::new();
        let folder = roots.local.join(&app.name);
        fs::write(folder.join("Slot1.sav"), b"fixture-private-contents").unwrap();
        let finding = scan_clean(&roots, &app).remove(0);
        let preview = format!("{:?}", finding.preview);
        assert!(preview.contains("Slot1.sav"));
        assert!(preview.contains("settings"));
        assert!(!preview.contains("private-contents"));
        assert!(!preview.contains("AppData"));
        assert!(
            inspect_tree(&folder, false)
                .unwrap()
                .matches(finding.bytes, Some(finding.fingerprint))
        );
    }

    #[test]
    fn only_exact_app_folders_are_eligible() {
        let (_temp, roots, mut app) = Fixture::new();
        fs::create_dir(roots.local.join("Sample App Pro")).unwrap();
        fs::create_dir_all(roots.roaming.join("Example Co/Sample App")).unwrap();
        app.name.push_str(" (x64)");
        let found = scan_clean(&roots, &app);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].bytes, 3);
        assert_eq!(found[1].path, roots.roaming.join("Example Co/Sample App"));
        app.publisher.clear();
        assert_eq!(scan_clean(&roots, &app).len(), 1);
        assert!(!roots.vault().exists());
    }

    #[test]
    #[ignore = "integration with live read-only inventory and a disposable profile"]
    fn cleanup_jobs_reconcile_partial_moves_and_history() {
        use crate::model::{Done, Job};
        // The isolated thread exits with its test-only profile override.
        std::thread::spawn(|| {
            let app = Program {
                name: format!("Unlatch Fixture {}", std::process::id()),
                publisher: "Northwind Tools".into(),
                ..Default::default()
            };
            let dir = std::env::temp_dir().join(format!(
                "ul-flow-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&dir).unwrap();
            TEST_PROFILE.with(|cell| cell.set(dir.clone()).unwrap());
            let roots = Roots::current().unwrap();
            assert_eq!(roots.local, dir.join("Local"));
            assert_eq!(roots.roaming, dir.join("Roaming"));
            let first = roots.local.join(&app.name);
            let second = roots.roaming.join(&app.publisher).join(&app.name);
            for path in [&first, &second] {
                fs::create_dir_all(path).unwrap();
                fs::write(path.join("sample.txt"), b"original").unwrap();
            }
            let run = |job: Job| job.run(&std::sync::atomic::AtomicBool::new(false)).unwrap();
            let Done::Scanned(before, _, _) = run(Job::Scan(app.clone())) else {
                panic!()
            };
            assert!(before.blocked.is_none(), "{:?}", before.blocked);
            assert_eq!(before.found.len(), 2);
            fs::write(second.join("sample.txt"), b"changed since scan").unwrap();
            let Done::Scanned(after, _, Some(_)) =
                run(Job::Move(app.clone(), before.found, FolderMode::Whole))
            else {
                panic!()
            };
            assert_eq!(after.app.publisher, app.publisher);
            assert_eq!(after.found.len(), 1);
            assert_eq!(after.found[0].path, second);
            assert!(
                after
                    .warnings
                    .iter()
                    .any(|w| w.contains(&second.display().to_string()))
            );
            assert!(!first.exists());
            let Done::History(events, _) = run(Job::History) else {
                panic!()
            };
            assert_eq!(events.len(), 2);
            assert!(!events[0].success && events[1].success);
            let Done::Backups(recovery) = run(Job::Recovery) else {
                panic!()
            };
            assert_eq!(recovery.folders.len(), 1);
            run(Job::ClearHistory(Some(events)));
            run(Job::Restore(recovery.folders[0].clone()));
            assert_eq!(fs::read(first.join("sample.txt")).unwrap(), b"original");
            run(Job::Move(app, after.found, FolderMode::Whole));
            let Done::Backups(mut recovery) = run(Job::Recovery) else {
                panic!()
            };
            assert_eq!(recovery.folders.len(), 1);
            assert_eq!(recovery.folders[0].original, second);
            run(Job::Purge(recovery.folders.pop().unwrap()));
            let Done::History(events, _) = run(Job::History) else {
                panic!()
            };
            assert_eq!(events.len(), 3);
            assert!(events.iter().all(|e| e.success));
            assert_eq!(events[0].action, "Delete permanently");
            assert_eq!(events[2].action, "Restore folder");
            assert!(backups_with_warnings().unwrap().0.is_empty());
            fs::remove_dir_all(dir).unwrap();
        })
        .join()
        .unwrap();
    }

    #[test]
    fn partial_scan_explains_skips_without_reporting_absent_folders() {
        let (_temp, roots, app) = Fixture::new();
        let ordinary_file = roots.roaming.join(&app.name);
        fs::write(&ordinary_file, b"keep").unwrap();
        let too_deep = roots.roaming.join(&app.publisher).join(&app.name);
        let nested = (0..65).fold(too_deep.clone(), |path, _| path.join("d"));
        fs::create_dir_all(nested).unwrap();

        let (found, warnings) = roots.scan(&app);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, roots.local.join(&app.name));
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].contains(&ordinary_file.display().to_string()));
        assert!(warnings[0].contains("ordinary directory"));
        assert!(warnings[1].contains(&too_deep.display().to_string()));
        assert!(warnings[1].contains("64 levels"));
        assert_eq!(fs::read(ordinary_file).unwrap(), b"keep");
        assert!(!roots.vault().exists());
    }

    #[test]
    fn shared_app_names_explain_why_no_folders_were_scanned() {
        let (_temp, roots, mut app) = Fixture::new();
        app.publisher.clone_from(&app.name);
        let (found, warnings) = roots.scan(&app);
        assert!(found.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("shared"));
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
    fn failed_move_removes_only_its_own_new_slot() {
        let (_temp, roots, app) = Fixture::new();
        fs::create_dir(roots.roaming.join(&app.name)).unwrap();
        let findings = scan_clean(&roots, &app);
        let other = roots.quarantine(&app, &findings[1]).unwrap();
        let error = roots
            .quarantine_with(&app, &findings[0], |_, dest| {
                assert!(dest.parent().unwrap().join("manifest.json").is_file());
                Err(io::Error::other("Move failed"))
            })
            .unwrap_err();
        assert_eq!(error.to_string(), "Move failed");
        assert_eq!(
            fs::read(findings[0].path.join("settings/data")).unwrap(),
            b"abc"
        );
        assert_eq!(verified_backups(&roots), [other]);
        assert_eq!(fs::read_dir(roots.vault()).unwrap().count(), 1);
    }

    #[test]
    fn failed_move_preserves_unexpected_slot_contents() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let mut slot = PathBuf::new();
        let result = roots.quarantine_with(&app, &found, |_, dest| {
            slot = dest.parent().unwrap().to_owned();
            fs::write(slot.join("unrelated"), b"keep")?;
            Err(io::Error::other("Move failed"))
        });
        assert!(result.unwrap_err().to_string().contains("Move failed"));
        assert_eq!(fs::read(found.path.join("settings/data")).unwrap(), b"abc");
        assert_eq!(fs::read(slot.join("unrelated")).unwrap(), b"keep");
        assert!(slot.join("manifest.json").is_file());
        let (backups, warnings) = roots.backups().unwrap();
        assert!(backups.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Unexpected files"));
    }

    #[test]
    fn error_after_a_completed_move_keeps_the_recovery_manifest() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let result = roots.quarantine_with(&app, &found, |source, dest| {
            move_folder(source, dest)?;
            Err(io::Error::other("Uncertain move result"))
        });
        assert!(result.is_err());
        assert!(!found.path.exists());
        let backups = verified_backups(&roots);
        assert_eq!(backups.len(), 1);
        roots.restore(&backups[0]).unwrap();
        assert_eq!(fs::read(found.path.join("settings/data")).unwrap(), b"abc");
    }

    #[test]
    fn metadata_only_slot_is_reported_without_offering_restore_or_purge() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let backup = roots.quarantine(&app, &found).unwrap();
        let slot = roots.vault().join(&backup.id);
        fs::rename(slot.join("data"), &found.path).unwrap();
        let manifest = fs::read(slot.join("manifest.json")).unwrap();
        let (backups, warnings) = roots.backups().unwrap();
        assert!(backups.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("Incomplete quarantine"));
        assert!(warnings[0].contains(&backup.id));
        assert!(roots.restore(&backup).is_err());
        assert!(roots.purge(&backup).is_err());
        assert_eq!(fs::read(slot.join("manifest.json")).unwrap(), manifest);
        assert_eq!(fs::read(found.path.join("settings/data")).unwrap(), b"abc");
    }

    #[test]
    fn selective_recovery_copies_equal_names_separately_after_whole_set_validation() {
        let (_temp, roots, app) = Fixture::new();
        let home = roots.local.join(&app.name);
        fs::write(home.join("data"), b"second").unwrap();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        let index = roots.browse_files(backup.clone()).unwrap();
        let ids: Vec<_> = ["data", r"settings\data"]
            .into_iter()
            .map(|path| index.rows().find(|(_, name)| *name == path).unwrap().0)
            .collect();
        assert!(roots.recover_files(&index, &[ids[0], ids[0]]).is_err());
        assert!(roots.recover_files(&index, &[ids[0], usize::MAX]).is_err());
        let first = index.multi_destination(ids[0]).unwrap();
        let second = index.multi_destination(ids[1]).unwrap();
        assert!(!first.parent().unwrap().exists());
        let results = roots.recover_files(&index, &ids).unwrap();
        assert_eq!(results.len(), 2);
        assert!(results.iter().all(Result::is_ok));
        assert_eq!(fs::read(first).unwrap(), b"second");
        assert_eq!(fs::read(second).unwrap(), b"abc");
        assert_eq!(verified_backups(&roots), vec![backup]);
    }

    #[test]
    fn cleanup_session_is_sealed_and_legacy_manifests_retain_the_original_hash_context() {
        let (_temp, roots, app) = Fixture::new();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        assert!(backup.session.is_some());
        let mut older = backup.clone();
        older.session = None;
        assert!(older.content_hash().is_err());
        older.sealed_hash = None;
        let old_json = serde_json::to_string(&older).unwrap();
        assert!(!old_json.contains("session"));
        let expected = format!(
            "Unlatch.Folder.v1/{:x}",
            Sha256::digest(old_json.as_bytes())
        );
        assert_eq!(older.hash_context().unwrap(), expected);
        older.sealed_hash = Some(
            crate::registry::vault::crypt(
                &expected,
                &backup.content_hash().unwrap().unwrap(),
                true,
            )
            .unwrap(),
        );
        let path = roots.vault().join(&backup.id).join("manifest.json");
        fs::write(path, serde_json::to_vec_pretty(&older).unwrap()).unwrap();
        assert_eq!(verified_backups(&roots), vec![older.clone()]);
        roots.restore(&older).unwrap();
        assert_eq!(
            fs::read(older.original.join("settings/data")).unwrap(),
            b"abc"
        );
    }

    #[test]
    fn selective_recovery_browses_all_files_and_keeps_the_backup_restorable() {
        let (_temp, roots, app) = Fixture::new();
        let home = roots.local.join(&app.name);
        for i in 0..96 {
            fs::write(home.join(format!("item-{i:02}")), b"other").unwrap();
        }
        fs::write(home.join("settings/привет.sav"), b"saved data").unwrap();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        let index = roots.browse_files(backup.clone()).unwrap();
        assert_eq!(index.rows().count(), 98);
        let (i, _) = index
            .rows()
            .find(|(_, name)| *name == r"settings\привет.sav")
            .unwrap();
        let destination = index.destination(i).unwrap();
        assert_eq!(index.file(i), Some((r"settings\привет.sav", 10)));
        assert!(!destination.parent().unwrap().exists());
        assert!(roots.recover_file(&index, 98).is_err());
        roots.recover_file(&index, i).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"saved data");
        assert_eq!(
            fs::read_dir(destination.parent().unwrap()).unwrap().count(),
            1
        );
        assert!(!home.exists());
        assert_eq!(verified_backups(&roots), vec![backup.clone()]);
        roots.restore(&backup).unwrap();
        assert_eq!(
            fs::read(home.join("settings/привет.sav")).unwrap(),
            b"saved data"
        );
    }

    #[test]
    fn selective_recovery_rejects_changed_files_or_a_new_destination_conflict() {
        let (_temp, roots, app) = Fixture::new();
        fs::write(roots.local.join(&app.name).join("sibling"), b"abc").unwrap();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        let index = roots.browse_files(backup.clone()).unwrap();
        let destination = index.destination(0).unwrap();
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(&destination, b"keep").unwrap();
        assert!(roots.recover_file(&index, 0).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"keep");
        let index = roots.browse_files(backup.clone()).unwrap();
        let (i, _) = index
            .rows()
            .find(|(_, name)| *name == r"settings\data")
            .unwrap();
        let path = roots.vault().join(&backup.id).join("data/sibling");
        fs::write(&path, b"xyz").unwrap();
        assert!(roots.recover_file(&index, i).is_err());
        assert!(!index.destination(i).unwrap().parent().unwrap().exists());
        assert_eq!(fs::read(&path).unwrap(), b"xyz");
        let mut legacy = backup;
        legacy.sealed_hash = None;
        assert!(roots.browse_files(legacy).is_err());
    }

    #[test]
    fn selective_recovery_jobs_only_write_after_confirmation_and_record_a_copy() {
        use crate::recovery_tools::{Action, Outcome};
        std::thread::spawn(|| {
            let (temp, roots, app) = Fixture::new();
            set_test_profile(temp.0.clone());
            let backup = roots
                .quarantine(&app, &scan_clean(&roots, &app)[0])
                .unwrap();
            let browse = Action::BrowseFiles(Box::new(backup.clone()));
            assert!(!browse.writing());
            let Outcome::FileList(Ok(index)) = browse.run() else {
                panic!("Missing verified file list");
            };
            let destination = index.destination(0).unwrap();
            assert!(!destination.exists());
            let copy = Action::RecoverFile(index, 0);
            assert!(copy.writing());
            assert!(matches!(copy.run(), Outcome::Restored(_)));
            let history = crate::history::load().unwrap();
            assert_eq!(history.len(), 1);
            assert!(history[0].success);
            assert_eq!(history[0].action, "Recover a file");
            assert_eq!(history[0].detail, destination.display().to_string());
            assert_eq!(fs::read(&destination).unwrap(), b"abc");
            assert_eq!(verified_backups(&roots), vec![backup]);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn restore_preview_checks_contents_and_never_changes_the_disk() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let backup = roots.quarantine(&app, &found).unwrap();
        let slot = roots.vault().join(&backup.id);
        let preview = roots.restore_preview(backup.clone()).unwrap();
        assert_eq!(preview.destination, found.path);
        assert!(preview.conflict.is_none());
        assert_eq!(preview.files, found.preview);
        assert!(!found.path.exists());
        assert!(!slot.join("pending").exists());
        assert!(!roots.local.join("Unlatch/Restored").exists());
        assert_eq!(verified_backups(&roots), vec![backup.clone()]);
        let path = slot.join("data/settings/data");
        fs::write(&path, b"altered").unwrap();
        assert!(roots.restore_preview(backup).is_err());
        assert_eq!(fs::read(path).unwrap(), b"altered");
    }

    #[test]
    fn restore_to_new_folder_preserves_the_reinstallation() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let backup = roots.quarantine(&app, &found).unwrap();
        fs::create_dir(&found.path).unwrap();
        fs::write(found.path.join("profile"), b"new").unwrap();
        let review = roots.restore_preview(backup.clone()).unwrap();
        assert!(review.conflict.is_some());
        assert_eq!(
            review.destination,
            roots.local.join("Unlatch/Restored").join(&backup.id)
        );
        assert!(!review.destination.exists());
        assert!(roots.restore(&backup).is_err());
        assert!(
            roots
                .restore_to(&backup, Some(&roots.local.join("other")))
                .is_err()
        );
        assert!(!roots.local.join("other").exists());
        roots
            .restore_to(&backup, Some(&review.destination))
            .unwrap();
        assert_eq!(fs::read(found.path.join("profile")).unwrap(), b"new");
        assert!(!found.path.join("settings").exists());
        assert_eq!(
            fs::read(review.destination.join("settings/data")).unwrap(),
            b"abc"
        );
        assert!(verified_backups(&roots).is_empty());
    }

    #[test]
    fn alternate_restore_refuses_a_new_conflict_and_a_changed_backup() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let backup = roots.quarantine(&app, &found).unwrap();
        fs::write(&found.path, b"new").unwrap();
        let review = roots.restore_preview(backup.clone()).unwrap();
        fs::create_dir_all(&review.destination).unwrap();
        fs::write(review.destination.join("keep"), b"keep").unwrap();
        assert!(
            roots
                .restore_to(&backup, Some(&review.destination))
                .is_err()
        );
        assert!(roots.restore_preview(backup.clone()).is_err());
        assert_eq!(fs::read(review.destination.join("keep")).unwrap(), b"keep");
        assert_eq!(fs::read(&found.path).unwrap(), b"new");
        assert_eq!(verified_backups(&roots), vec![backup.clone()]);
        fs::rename(
            &review.destination,
            review.destination.with_extension("other"),
        )
        .unwrap();
        let data = roots.vault().join(&backup.id).join("data/settings/data");
        fs::write(&data, b"updated").unwrap();
        assert!(
            roots
                .restore_to(&backup, Some(&review.destination))
                .is_err()
        );
        assert!(!review.destination.exists());
        assert_eq!(fs::read(data).unwrap(), b"updated");
    }

    #[test]
    fn recovery_actions_preview_then_record_the_alternate_destination() {
        use crate::recovery_tools::{Action, Outcome};
        std::thread::spawn(|| {
            let (temp, roots, app) = Fixture::new();
            set_test_profile(temp.0.clone());
            let backup = roots
                .quarantine(&app, &scan_clean(&roots, &app)[0])
                .unwrap();
            fs::create_dir(&backup.original).unwrap();
            let preview = Action::Preview(Box::new(backup));
            assert!(!preview.writing());
            let Outcome::Previewed(Ok(review)) = preview.run() else {
                panic!("Missing verified preview");
            };
            assert!(review.conflict.is_some());
            let destination = review.destination;
            let restore = Action::RestoreAside(Box::new(review.backup), destination.clone());
            assert!(restore.writing());
            assert!(matches!(restore.run(), Outcome::Restored(_)));
            let history = crate::history::load().unwrap();
            assert_eq!(history.len(), 1);
            assert!(history[0].success);
            assert_eq!(history[0].detail, destination.display().to_string());
            assert_eq!(fs::read(destination.join("settings/data")).unwrap(), b"abc");
        })
        .join()
        .unwrap();
    }

    #[test]
    fn interrupted_alternate_restore_identifies_its_destination_without_retrying() {
        let (_temp, roots, app) = Fixture::new();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        let slot = roots.vault().join(&backup.id);
        let target = roots.restored_folder(&backup.id);
        fs::create_dir(target.parent().unwrap()).unwrap();
        drop(begin(&slot, Operation::RestoreAside).unwrap());
        fs::rename(slot.join("data"), &target).unwrap();
        let (items, warnings) = roots.backups().unwrap();
        assert!(items.is_empty());
        assert!(
            warnings
                .iter()
                .any(|w| w.contains(&target.display().to_string()))
        );
        assert_eq!(fs::read(target.join("settings/data")).unwrap(), b"abc");
        assert!(!backup.original.exists());
    }

    #[test]
    fn round_trip_preserves_content_and_refuses_overwrites() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let backup = roots.quarantine(&app, &found).unwrap();
        assert!(!found.path.exists());
        assert_eq!(verified_backups(&roots), vec![backup.clone()]);
        fs::create_dir(&found.path).unwrap();
        assert!(roots.restore(&backup).is_err());
        assert_eq!(verified_backups(&roots).len(), 1);
        fs::remove_dir(&found.path).unwrap();
        roots.restore(&backup).unwrap();
        assert_eq!(fs::read(found.path.join("settings/data")).unwrap(), b"abc");
        assert!(verified_backups(&roots).is_empty());
    }

    fn backup_without_publisher_dir(roots: &Roots, app: &Program) -> Backup {
        let publisher = roots.roaming.join(&app.publisher);
        let original = publisher.join(&app.name);
        fs::create_dir_all(&original).unwrap();
        fs::write(original.join("prefs"), b"original").unwrap();
        let finding = scan_clean(roots, app)
            .into_iter()
            .find(|item| item.path == original)
            .unwrap();
        let backup = roots.quarantine(app, &finding).unwrap();
        fs::remove_dir(publisher).unwrap();
        backup
    }

    #[test]
    fn restore_recreates_only_the_missing_publisher_directory() {
        let (_temp, roots, app) = Fixture::new();
        let backup = backup_without_publisher_dir(&roots, &app);
        fs::remove_dir(&roots.roaming).unwrap();
        assert!(roots.restore(&backup).is_err());
        assert!(!roots.roaming.exists());
        assert_eq!(verified_backups(&roots), vec![backup.clone()]);

        fs::create_dir(&roots.roaming).unwrap();
        roots.restore(&backup).unwrap();
        let prefs = roots.roaming.join("Example Co/Sample App/prefs");
        assert_eq!(fs::read(prefs).unwrap(), b"original");
        assert!(verified_backups(&roots).is_empty());
    }

    #[test]
    fn restore_never_recreates_an_appdata_root_for_a_direct_child() {
        let (_temp, roots, app) = Fixture::new();
        let original = roots.roaming.join(&app.name);
        fs::create_dir(&original).unwrap();
        let finding = scan_clean(&roots, &app)
            .into_iter()
            .find(|item| item.path == original)
            .unwrap();
        let backup = roots.quarantine(&app, &finding).unwrap();
        fs::remove_dir(&roots.roaming).unwrap();
        assert!(roots.restore(&backup).is_err());
        assert!(!roots.roaming.exists());
        assert_eq!(verified_backups(&roots), vec![backup]);
    }

    #[test]
    fn restore_verifies_the_reviewed_backup_and_data_before_creating_a_parent() {
        let (_temp, roots, app) = Fixture::new();
        let backup = backup_without_publisher_dir(&roots, &app);
        let publisher = roots.roaming.join(&app.publisher);
        let mut stale = backup.clone();
        stale.bytes += 1;
        assert!(roots.restore(&stale).is_err());
        assert!(!publisher.exists());

        let prefs = roots.vault().join(&backup.id).join("data/prefs");
        fs::write(&prefs, b"changed").unwrap();
        assert!(roots.restore(&backup).is_err());
        assert!(!publisher.exists());
        assert_eq!(fs::read(prefs).unwrap(), b"changed");
    }

    #[test]
    fn restore_refuses_a_file_in_place_of_the_publisher_directory() {
        let (_temp, roots, app) = Fixture::new();
        let backup = backup_without_publisher_dir(&roots, &app);
        let publisher = roots.roaming.join(&app.publisher);
        fs::write(&publisher, b"keep").unwrap();
        assert!(roots.restore(&backup).is_err());
        assert_eq!(fs::read(publisher).unwrap(), b"keep");
        assert_eq!(verified_backups(&roots), vec![backup]);
    }

    #[test]
    fn stale_finding_rejects_replacement_even_with_equal_size() {
        let (_temp, roots, app) = Fixture::new();
        let mut found = scan_clean(&roots, &app).remove(0);
        fs::rename(&found.path, roots.local.join("Previous")).unwrap();
        fs::create_dir(&found.path).unwrap();
        fs::write(found.path.join("other"), b"xyz").unwrap();
        assert!(roots.quarantine(&app, &found).is_err());
        found.path = roots.local.join("Previous");
        assert!(roots.quarantine(&app, &found).is_err());
        assert!(!roots.vault().exists());
    }

    #[test]
    fn recovery_lists_good_backups_alongside_damaged_and_incomplete_slots() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let good = roots.quarantine(&app, &found).unwrap();
        let missing = roots.vault().join("a".repeat(32));
        let corrupt = roots.vault().join("b".repeat(32));
        let incomplete = roots.vault().join("c".repeat(32));
        for slot in [&missing, &corrupt] {
            fs::create_dir_all(slot.join("data")).unwrap();
            fs::write(slot.join("data/keep"), b"untouched").unwrap();
        }
        fs::write(corrupt.join("manifest.json"), b"{").unwrap();
        fs::create_dir(&incomplete).unwrap();
        fs::write(incomplete.join("manifest.json"), b"{}").unwrap();

        let (backups, warnings) = roots.backups().unwrap();
        assert_eq!(backups, vec![good.clone()]);
        assert_eq!(warnings.len(), 3);
        for slot in [&missing, &corrupt, &incomplete] {
            assert!(
                warnings
                    .iter()
                    .any(|w| w.contains(&slot.display().to_string()))
            );
        }
        assert!(warnings.iter().any(|w| w.contains("Missing manifest.json")));
        assert!(warnings.iter().any(|w| w.contains("Missing data folder")));

        roots.restore(&good).unwrap();
        let (backups, warnings) = roots.backups().unwrap();
        assert!(backups.is_empty());
        assert_eq!(warnings.len(), 3);
        assert!(guard_path(&roots.vault()).is_ok());
        for slot in [&missing, &corrupt] {
            assert_eq!(fs::read(slot.join("data/keep")).unwrap(), b"untouched");
        }
    }

    #[test]
    fn changed_data_is_withheld_even_if_the_manifest_parses() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let backup = roots.quarantine(&app, &found).unwrap();
        let path = roots.vault().join(&backup.id).join("data/settings/data");
        fs::write(&path, b"changed").unwrap();
        let (backups, warnings) = roots.backups().unwrap();
        assert!(backups.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("changed"));
        assert!(roots.restore(&backup).is_err());
        assert!(roots.purge(&backup).is_err());
        assert_eq!(fs::read(path).unwrap(), b"changed");
    }

    #[test]
    fn rejects_changed_manifests_and_traversal_ids() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let mut backup = roots.quarantine(&app, &found).unwrap();
        let slot = roots.vault().join(&backup.id);
        backup.original = roots.local.join("../forged");
        fs::write(
            slot.join("manifest.json"),
            serde_json::to_vec(&backup).unwrap(),
        )
        .unwrap();
        let (backups, warnings) = roots.backups().unwrap();
        assert!(backups.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains(&backup.id));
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
        let findings = scan_clean(&roots, &app);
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
        assert_eq!(verified_backups(&roots), vec![other.clone()]);
        roots.restore(&other).unwrap();
        assert_eq!(fs::read(other.original.join("other")).unwrap(), b"keep");
    }

    #[test]
    fn purge_rejects_unknown_files_and_equal_size_replacements() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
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
        let found = scan_clean(&roots, &app).remove(0);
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
    fn cache_quarantine_keeps_sibling_profiles_and_rebuilds_validated_parents() {
        let (_temp, roots, app) = Fixture::new();
        let cache = roots.local.join(&app.name).join("GPUCache");
        fs::create_dir(&cache).unwrap();
        fs::write(cache.join("scratch"), b"temporary").unwrap();
        let finding = roots.review(&app, &cache).unwrap();
        assert!(!finding.preview.personal_data());
        let backup = roots.quarantine(&app, &finding).unwrap();
        assert!(backup.has_checksum());
        assert_eq!(
            fs::read(roots.local.join("Sample App/settings/data")).unwrap(),
            b"abc"
        );
        assert!(!cache.exists());
        roots.restore(&backup).unwrap();
        assert_eq!(fs::read(cache.join("scratch")).unwrap(), b"temporary");

        let app_dir = roots.roaming.join(&app.publisher).join(&app.name);
        let cache = app_dir.join("cache2");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("texture.bin"), b"one").unwrap();
        let backup = roots
            .quarantine(&app, &roots.review(&app, &cache).unwrap())
            .unwrap();
        fs::remove_dir(&app_dir).unwrap();
        fs::remove_dir(app_dir.parent().unwrap()).unwrap();
        roots.restore(&backup).unwrap();
        assert_eq!(fs::read(cache.join("texture.bin")).unwrap(), b"one");
    }

    #[test]
    fn deep_targets_reject_shared_roots_alternate_spellings_and_unknown_children() {
        let (_temp, roots, app) = Fixture::new();
        for path in [
            roots.local.join("Programs"),
            roots.roaming.join("Programs").join(&app.name),
            roots.local.join(&app.name).join("settings"),
            roots.local.join(&app.name).join(r".\Cache"),
            roots.local.join(&app.name).join(r"Cache\.."),
            roots.local.join("Programs").join(&app.name).join("Cache"),
            roots.local.join("Cache"),
        ] {
            assert!(
                roots
                    .validate(&app.name, &app.publisher, &path, true)
                    .is_err(),
                "{path:?}"
            );
        }
        let install = roots.local.join("Programs").join(&app.name);
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("app.exe"), b"fixture").unwrap();
        assert!(
            roots
                .validate(&app.name, &app.publisher, &install, false)
                .is_err()
        );
        let backup = roots
            .quarantine(&app, &roots.review(&app, &install).unwrap())
            .unwrap();
        roots.restore(&backup).unwrap();
        assert_eq!(fs::read(install.join("app.exe")).unwrap(), b"fixture");
    }

    #[test]
    fn verify_is_read_only_refreshes_registry_and_resets_on_normal_load() {
        use crate::model::Recovery;
        use crate::recovery_tools::{Action, Outcome, integrity_label};

        std::thread::spawn(|| {
            let (temp, roots, app) = Fixture::new();
            set_test_profile(temp.0.clone());
            let backup = roots
                .quarantine(&app, &scan_clean(&roots, &app)[0])
                .unwrap();
            let slot = roots.vault().join(&backup.id);
            let manifest = fs::read(slot.join("manifest.json")).unwrap();
            let initial = Recovery::load();
            assert!(!initial.content_checked);
            assert_eq!(
                integrity_label(&initial.folders[0], false),
                "Metadata checked"
            );
            let vault = roots.local.join("Unlatch/RegistryBackups");
            fs::create_dir_all(&vault).unwrap();
            let broken = vault.join("00000000000000000000000000000001.ulreg");
            fs::write(&broken, b"invalid ciphertext").unwrap();

            assert!(!Action::Verify.writing());
            let Outcome::Verified(items) = Action::Verify.run() else {
                panic!()
            };
            assert!(items.content_checked);
            assert_eq!(items.folders, std::slice::from_ref(&backup));
            assert_eq!(integrity_label(&items.folders[0], true), "SHA-256 verified");
            assert!(items.registry_warning && !items.folder_warning);
            assert!(items.warnings.iter().any(|w| w.contains(".ulreg")));
            assert_eq!(fs::read(&broken).unwrap(), b"invalid ciphertext");
            assert_eq!(fs::read(slot.join("manifest.json")).unwrap(), manifest);
            assert_eq!(fs::read(slot.join("data/settings/data")).unwrap(), b"abc");
            assert!(pending(&slot).unwrap().is_none());
            assert!(!backup.original.exists());
            assert!(!Recovery::load().content_checked);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn checksum_stops_same_size_content_changes_even_when_metadata_is_preserved() {
        let (_temp, roots, app) = Fixture::new();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        let data = roots.vault().join(&backup.id).join("data");
        let item = data.join("settings/data");
        let modified = item.metadata().unwrap().modified().unwrap();
        fs::write(&item, b"xyz").unwrap();
        OpenOptions::new()
            .write(true)
            .open(&item)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let tree = inspect_tree(&data, false).unwrap();
        assert!(tree.matches(backup.bytes, backup.fingerprint));
        assert_ne!(
            backup.content_hash().unwrap(),
            Some(hash_tree(&data, false).unwrap().content)
        );
        assert_eq!(verified_backups(&roots), std::slice::from_ref(&backup));
        let (checked, warnings) = roots.list_backups(true).unwrap();
        assert!(checked.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("SHA-256 mismatch"));
        assert!(warnings[0].contains(&backup.id));
        assert!(roots.restore(&backup).is_err());
        assert!(roots.purge(&backup).is_err());
        assert_eq!(fs::read(item).unwrap(), b"xyz");
    }

    #[test]
    fn new_manifests_cannot_lose_their_checksum_or_retarget_a_valid_sibling() {
        let (_temp, roots, app) = Fixture::new();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        let manifest = roots.vault().join(&backup.id).join("manifest.json");
        let mut retarget = backup.clone();
        retarget.original = roots.roaming.join(&app.name);
        let mut stripped = backup;
        stripped.sealed_hash = None;
        for altered in [retarget, stripped] {
            fs::write(&manifest, serde_json::to_vec(&altered).unwrap()).unwrap();
            assert!(roots.backups().unwrap().0.is_empty());
            assert!(roots.restore(&altered).is_err());
            assert!(roots.purge(&altered).is_err());
        }
    }

    #[test]
    fn interrupted_purge_is_reviewed_before_recovery_and_never_auto_resumed() {
        let (_temp, roots, app) = Fixture::new();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        let slot = roots.vault().join(&backup.id);
        drop(begin(&slot, Operation::Purge).unwrap());
        let (listed, warnings) = roots.backups().unwrap();
        assert!(warnings.iter().any(|w| w.contains("Interrupted purge")));
        assert_eq!(listed, std::slice::from_ref(&backup));
        assert_eq!(fs::read(slot.join("data/settings/data")).unwrap(), b"abc");
        roots.restore(&backup).unwrap();
        assert_eq!(
            fs::read(backup.original.join("settings/data")).unwrap(),
            b"abc"
        );
        assert!(!slot.exists());
    }

    #[test]
    fn interrupted_purge_never_treats_a_partial_folder_as_a_complete_backup() {
        let (_temp, roots, app) = Fixture::new();
        fs::write(roots.local.join(&app.name).join("still-here"), b"keep").unwrap();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        let slot = roots.vault().join(&backup.id);
        drop(begin(&slot, Operation::Purge).unwrap());
        fs::remove_file(slot.join("data/settings/data")).unwrap();
        let (listed, warnings) = roots.backups().unwrap();
        assert!(listed.is_empty());
        assert!(warnings.iter().any(|w| w.contains("Interrupted purge")));
        assert!(roots.restore(&backup).is_err());
        assert!(roots.purge(&backup).is_err());
        assert_eq!(fs::read(slot.join("data/still-here")).unwrap(), b"keep");
    }

    #[test]
    fn interrupted_restore_never_repeats_a_completed_move() {
        let (_temp, roots, app) = Fixture::new();
        let backup = roots
            .quarantine(&app, &scan_clean(&roots, &app)[0])
            .unwrap();
        let slot = roots.vault().join(&backup.id);
        drop(begin(&slot, Operation::Restore).unwrap());
        fs::rename(slot.join("data"), &backup.original).unwrap();
        let (listed, warnings) = roots.backups().unwrap();
        assert!(listed.is_empty());
        assert!(warnings.iter().any(|w| w.contains("Interrupted restore")));
        assert!(roots.restore(&backup).is_err());
        assert_eq!(
            fs::read(backup.original.join("settings/data")).unwrap(),
            b"abc"
        );
        assert!(slot.join("manifest.json").is_file());
    }

    #[test]
    fn older_manifests_are_rechecked_against_the_reviewed_tree() {
        let (_temp, roots, app) = Fixture::new();
        let found = scan_clean(&roots, &app).remove(0);
        let mut backup = roots.quarantine(&app, &found).unwrap();
        // Reproduce the original timestamp-only ID and pre-checksum schema.
        let current = roots.vault().join(&backup.id);
        backup.id.replace_range(..2, "00");
        let slot = roots.vault().join(&backup.id);
        fs::rename(current, &slot).unwrap();
        backup.sealed_hash = None;
        backup.fingerprint = None;
        fs::write(
            slot.join("manifest.json"),
            serde_json::to_vec(&backup).unwrap(),
        )
        .unwrap();
        let reviewed = verified_backups(&roots).remove(0);
        assert!(reviewed.fingerprint.is_some());
        let (checked, warnings) = roots.list_backups(true).unwrap();
        assert!(warnings.is_empty());
        assert_eq!(checked, std::slice::from_ref(&reviewed));
        assert!(!checked[0].has_checksum());
        assert!(
            crate::recovery_tools::integrity_label(&checked[0], true).contains("No saved checksum")
        );
        let item = slot.join("data/settings/data");
        fs::rename(&item, roots.local.join("previous")).unwrap();
        fs::write(&item, b"xyz").unwrap();
        assert!(roots.purge(&reviewed).is_err());
        assert_eq!(fs::read(&item).unwrap(), b"xyz");
        let reviewed = verified_backups(&roots).remove(0);
        roots.purge(&reviewed).unwrap();
        assert!(!slot.exists());
    }
}
