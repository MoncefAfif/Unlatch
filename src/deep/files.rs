//! Bounded local metadata scan. We never traverse junctions, run shortcuts,
//! recurse outside exact candidates or read document contents here.
use super::{Progress, rules};
use crate::cleanup;
use std::{
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, GetDriveTypeW},
    System::WindowsProgramming::DRIVE_FIXED,
    UI::Shell::{
        CSIDL_APPDATA, CSIDL_COMMON_APPDATA, CSIDL_COMMON_DESKTOPDIRECTORY, CSIDL_COMMON_PROGRAMS,
        CSIDL_DESKTOPDIRECTORY, CSIDL_LOCAL_APPDATA, CSIDL_PROGRAM_FILES, CSIDL_PROGRAM_FILESX86,
        CSIDL_PROGRAMS,
    },
};

pub(super) use crate::cleanup::CACHES;
const MAX_VISITS: usize = 150_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Area {
    Data,
    Programs,
    Shared,
    Temp,
    Shortcut,
}

pub(super) fn known(folder: u32) -> io::Result<PathBuf> {
    let path = cleanup::known_folder(folder)?;
    let drive = path
        .ancestors()
        .last()
        .and_then(Path::to_str)
        .filter(|d| d.len() == 3 && d.ends_with(":\\") && d.as_bytes()[0].is_ascii_alphabetic())
        .ok_or_else(|| io::Error::other("Expected a drive letter."))?;
    let root: Vec<_> = drive.encode_utf16().chain([0]).collect();
    // SAFETY: the pointer holds a checked, terminated drive root for this call.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return Err(io::Error::other("Not a fixed local drive."));
    }
    Ok(path)
}

pub(super) fn roots(skipped: &mut usize) -> Vec<(Area, PathBuf)> {
    let mut result = vec![];
    for (area, id) in [
        (Area::Data, CSIDL_LOCAL_APPDATA),
        (Area::Data, CSIDL_APPDATA),
        (Area::Shared, CSIDL_COMMON_APPDATA),
        (Area::Shared, CSIDL_PROGRAM_FILES),
        (Area::Shared, CSIDL_PROGRAM_FILESX86),
        (Area::Shortcut, CSIDL_PROGRAMS),
        (Area::Shortcut, CSIDL_COMMON_PROGRAMS),
        (Area::Shortcut, CSIDL_DESKTOPDIRECTORY),
        (Area::Shortcut, CSIDL_COMMON_DESKTOPDIRECTORY),
    ] {
        let Ok(root) = known(id) else {
            *skipped += 1;
            continue;
        };
        if id == CSIDL_LOCAL_APPDATA {
            result.push((Area::Programs, root.join("Programs")));
            result.push((Area::Temp, root.join("Temp")));
        }
        if !result.iter().any(|(_, p)| p == &root) {
            result.push((area, root));
        }
    }
    result
}

#[derive(Clone, Debug, Default)]
pub(super) struct Stats {
    pub files: usize,
    pub bytes: u64,
    pub cache: u64,
    pub logs: u64,
    pub settings: u64,
    pub personal: u64,
    pub hints: usize,
    pub settings_hints: usize,
    pub other_hints: bool,
    pub incomplete: bool,
}

impl Stats {
    pub fn add(&mut self, other: &Self) {
        self.files += other.files;
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.cache = self.cache.saturating_add(other.cache);
        self.logs = self.logs.saturating_add(other.logs);
        self.settings = self.settings.saturating_add(other.settings);
        self.personal = self.personal.saturating_add(other.personal);
        self.hints += other.hints;
        self.settings_hints += other.settings_hints;
        self.other_hints |= other.other_hints;
        self.incomplete |= other.incomplete;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Other,
    Cache,
    Log,
    Personal,
    Settings,
}

impl Kind {
    fn child(self, name: &str, directory: bool) -> Self {
        let lower = name.to_ascii_lowercase();
        if self == Self::Personal || crate::recovery_tools::personal_file_name(&lower) {
            Self::Personal
        } else if directory && CACHES.iter().any(|s| s.eq_ignore_ascii_case(name)) {
            Self::Cache
        } else if lower == "logs" || lower.ends_with(".log") {
            Self::Log
        } else {
            self
        }
    }
}

fn visit(
    path: &Path,
    kind: Kind,
    depth: usize,
    progress: &Progress,
    stats: &mut Stats,
    seen: &mut Option<super::space::Distinct>,
) -> io::Result<()> {
    if depth >= 48 {
        stats.incomplete = true;
        return Ok(());
    }
    let _guard = cleanup::guard_path(path)?;
    for entry in fs::read_dir(path)? {
        if progress.cancelled() || progress.entries.fetch_add(1, Relaxed) >= MAX_VISITS {
            stats.incomplete = true;
            return Ok(());
        }
        let entry = entry?;
        let Some(name) = entry
            .file_name()
            .into_string()
            .ok()
            .filter(|s| !s.contains([':', '/', '\\']) && !s.ends_with([' ', '.']))
        else {
            stats.incomplete = true;
            continue;
        };
        // DirEntry::metadata uses FindFirstFile data on Windows and does not follow links.
        let meta = entry.metadata()?;
        if meta.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_SYSTEM) != 0 {
            stats.incomplete = true;
            continue;
        }
        // Keep the original conservative hint in scans. Only the read-only
        // size chart separates settings from the personal data category.
        let child = if seen.is_some()
            && kind != Kind::Personal
            && crate::recovery_tools::settings_name(&name)
        {
            Kind::Settings
        } else {
            kind.child(&name, meta.is_dir())
        };
        if crate::recovery_tools::settings_name(&name) {
            stats.settings_hints += 1;
        } else if crate::recovery_tools::personal_file_name(&name) {
            stats.other_hints = true;
        }
        if child == Kind::Personal && kind != Kind::Personal {
            stats.hints += 1;
        }
        if meta.is_dir() {
            if visit(&entry.path(), child, depth + 1, progress, stats, seen).is_err() {
                stats.incomplete = true;
            }
        } else {
            if let Some(index) = seen {
                match index.include(&entry.path()) {
                    Ok(true) => (),
                    Ok(false) => continue,
                    Err(_) => {
                        stats.incomplete = true;
                        continue;
                    }
                }
            }
            stats.files += 1;
            stats.bytes = stats.bytes.saturating_add(meta.len());
            let slot = match child {
                Kind::Personal => &mut stats.personal,
                Kind::Cache => &mut stats.cache,
                Kind::Log => &mut stats.logs,
                Kind::Settings => &mut stats.settings,
                Kind::Other => continue,
            };
            *slot = slot.saturating_add(meta.len());
        }
    }
    Ok(())
}

pub(super) fn measure(path: &Path, cache: bool, progress: &Progress) -> io::Result<Stats> {
    measure_indexed(path, cache, progress, &mut None)
}
pub(super) fn measure_indexed(
    path: &Path,
    cache: bool,
    progress: &Progress,
    seen: &mut Option<super::space::Distinct>,
) -> io::Result<Stats> {
    let _guard = cleanup::guard_path(path)?;
    let mut stats = Stats::default();
    let kind = if cache { Kind::Cache } else { Kind::Other };
    if visit(path, kind, 0, progress, &mut stats, seen).is_err() {
        stats.incomplete = true;
    }
    Ok(stats)
}

pub(super) fn shortcut(path: &Path) -> io::Result<Stats> {
    let _guard = cleanup::guard_path(
        path.parent()
            .ok_or_else(|| io::Error::other("Missing parent"))?,
    )?;
    let metadata = path.symlink_metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("Linked shortcut"));
    }
    Ok(Stats {
        files: 1,
        bytes: metadata.len(),
        ..Default::default()
    })
}

// Discovery deliberately requires a reviewed rule or a direct cache folder.
// An unknown or unlisted directory is never sufficient authority to move it.
pub(super) fn discover(root: &Path, progress: &Progress) -> io::Result<Vec<(String, bool)>> {
    let _guard = cleanup::guard_path(root)?;
    let mut result = Vec::new();
    for entry in fs::read_dir(root)? {
        if progress.cancelled() {
            break;
        }
        if progress.entries.fetch_add(1, Relaxed) >= 4096 {
            return Err(io::Error::other("Discovery limit reached."));
        }
        let entry = entry?;
        let Some(name) = entry
            .file_name()
            .into_string()
            .ok()
            .filter(|s| rules::component(s))
        else {
            continue;
        };
        let meta = entry.metadata()?;
        if !meta.is_dir()
            || meta.file_attributes() & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_SYSTEM) != 0
        {
            continue;
        }
        let rule = rules::by_folder(&name).is_some();
        if rule
            || CACHES
                .iter()
                .any(|cache| cleanup::guard_path(&entry.path().join(cache)).is_ok())
        {
            result.push((name, rule));
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_priority_and_cache_isolation_on_disposable_files() {
        let root = std::env::temp_dir().join(format!(
            "unlatch-deep-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let cache = root.join("Cache");
        let profile = root.join("Profile 1");
        fs::create_dir(&cache).unwrap();
        fs::create_dir(&profile).unwrap();
        let files = [
            (cache.join("chunk"), 12),
            (cache.join("save.sav"), 4),
            (profile.join("index"), 17),
            (root.join("trace.log"), 3),
        ];
        for (path, size) in &files {
            fs::write(path, vec![0; *size]).unwrap();
        }
        let stats = measure(&root, false, &Progress::default()).unwrap();
        let sub = measure(&cache, true, &Progress::default()).unwrap();
        let stopped = Progress::default();
        stopped.stop.store(true, Relaxed);
        let interrupted = measure(&root, false, &stopped).unwrap();
        for (path, _) in files {
            fs::remove_file(path).unwrap();
        }
        for dir in [cache, profile, root] {
            fs::remove_dir(dir).unwrap();
        }
        assert_eq!(
            (
                stats.bytes,
                stats.files,
                stats.cache,
                stats.logs,
                stats.personal
            ),
            (36, 4, 12, 3, 21)
        );
        assert_eq!(sub.hints, 1);
        assert!(!stats.incomplete);
        assert!(interrupted.incomplete);
    }
}

#[cfg(test)]
#[test]
fn cache_and_file_preview_use_the_same_personal_file_hints() {
    for file in [
        "slot.gamesave",
        "prefs.js",
        "world.sav",
        "profiles.ini",
        "chunk.bin",
    ] {
        let mut sample = crate::recovery_tools::Preview::default();
        sample.observe(Path::new(file), false, 1);
        assert_eq!(
            Kind::Cache.child(file, false) == Kind::Personal,
            sample.personal_data(),
            "{file}"
        );
        assert_eq!(sample.personal_data(), file != "chunk.bin");
    }
}
