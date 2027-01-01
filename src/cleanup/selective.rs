//! Copy verified regular files without disturbing the quarantine manifest.
//! The UI supplies an index, never a source path or destination.
use super::*;

struct Entry {
    relative: String,
    bytes: u64,
    digest: [u8; 32],
}

pub(crate) struct FileIndex {
    backup: Backup,
    directory: PathBuf,
    entries: Vec<Entry>,
    name_bytes: usize,
    skipped: usize,
}

// Only show unambiguous Windows filenames that can be displayed losslessly.
// The walk already rejects links, hard links, streams and system files.
fn ordinary_relative(relative: &str) -> bool {
    !relative.is_empty()
        && relative.split('\\').all(|name| {
            !name.is_empty()
                && !name.ends_with([' ', '.'])
                && (name.starts_with('.') || ordinary_stem(name))
                && !name.chars().any(|c| {
                    c.is_control()
                        || r#"<>:"/|?*"#.contains(c)
                        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
        })
}

impl FileIndex {
    #[cfg(test)]
    pub(crate) fn sample() -> Self {
        let mut index = Self {
            backup: sample_backup(),
            directory: PathBuf::from(r"C:\Demo\Restored\Files\test"),
            entries: Vec::new(),
            name_bytes: 0,
            skipped: 0,
        };
        for (path, size) in [
            (r"settings\preferences.ini", 2048),
            (r"games\world.sav", 128),
        ] {
            index.observe(Path::new(path), size, [0; 32]).unwrap();
        }
        index
    }

    pub(super) fn observe(
        &mut self,
        relative: &Path,
        bytes: u64,
        digest: [u8; 32],
    ) -> io::Result<()> {
        let Some(name) = relative.to_str().filter(|s| ordinary_relative(s)) else {
            self.skipped += 1;
            return Ok(());
        };
        // The existing 100,000 item limit alone would let very deep trees
        // allocate gigabytes in repeated path prefixes.
        self.name_bytes += name.len();
        if self.name_bytes > 32 * 1024 * 1024 {
            return Err(io::Error::other(
                "The file list exceeds 32 MiB of path names. Review the whole folder instead.",
            ));
        }
        self.entries.push(Entry {
            relative: name.to_owned(),
            bytes,
            digest,
        });
        Ok(())
    }

    pub(crate) fn browse(backup: Backup) -> Result<Self, String> {
        Roots::current()
            .and_then(|roots| roots.browse_files(backup))
            .map_err(|e| e.to_string())
    }

    pub(crate) fn backup(&self) -> &Backup {
        &self.backup
    }

    pub(crate) fn skipped(&self) -> usize {
        self.skipped
    }

    pub(crate) fn rows(&self) -> impl ExactSizeIterator<Item = (usize, &str)> {
        self.entries
            .iter()
            .enumerate()
            .map(|(i, e)| (i, e.relative.as_str()))
    }

    pub(crate) fn file(&self, i: usize) -> Option<(&str, u64)> {
        self.entries.get(i).map(|e| (e.relative.as_str(), e.bytes))
    }

    pub(crate) fn destination(&self, i: usize) -> Option<PathBuf> {
        let entry = self.entries.get(i)?;
        Some(self.directory.join(Path::new(&entry.relative).file_name()?))
    }

    pub(crate) fn recover(&self, i: usize) -> Result<(), String> {
        Roots::current()
            .and_then(|roots| roots.recover_file(self, i))
            .map_err(|e| e.to_string())
    }

    /// Each selected file gets a fixed numbered subfolder so equal filenames
    /// from different source directories can never overwrite one another.
    pub(crate) fn multi_destination(&self, i: usize) -> Option<PathBuf> {
        let entry = self.entries.get(i)?;
        Some(
            self.directory
                .join(format!("{i:05}"))
                .join(Path::new(&entry.relative).file_name()?),
        )
    }

    pub(crate) fn recover_many(&self, ids: &[usize]) -> Result<Vec<io::Result<()>>, String> {
        if ids.len() < 2 {
            return Err("Choose at least two files.".into());
        }
        Roots::current()
            .and_then(|roots| roots.recover_files(self, ids))
            .map_err(|e| e.to_string())
    }
}

impl Roots {
    fn files_root(&self) -> PathBuf {
        self.local.join("Unlatch").join("Restored").join("Files")
    }

    pub(super) fn browse_files(&self, backup: Backup) -> io::Result<FileIndex> {
        if !valid_id(&backup.id) || !backup.has_checksum() {
            return Err(io::Error::other(
                "File recovery requires a backup with a saved checksum.",
            ));
        }
        let slot = self.vault().join(&backup.id);
        let _slot = guard_path(&slot)?;
        if !slot_has_data(&slot)? {
            return Err(io::Error::other("Missing data folder."));
        }
        let data = directory(&slot.join("data"), false)?;
        let manifest = read_only_handle(&slot.join("manifest.json"))?;
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?;
        let directory = self.files_root().join(format!("{:032x}", time.as_nanos()));
        self.check_destination(&directory)?;
        let mut index = FileIndex {
            backup: backup.clone(),
            directory,
            entries: Vec::new(),
            name_bytes: 0,
            skipped: 0,
        };
        self.preflight(
            &slot,
            &backup,
            &data,
            &manifest,
            false,
            Some(Observation::Files(&mut index)),
        )?;
        Ok(index)
    }

    pub(super) fn recover_file(&self, index: &FileIndex, i: usize) -> io::Result<()> {
        self.recover_files(index, &[i])?
            .pop()
            .ok_or_else(|| io::Error::other("Choose a file again."))?
    }

    pub(super) fn recover_files(
        &self,
        index: &FileIndex,
        ids: &[usize],
    ) -> io::Result<Vec<io::Result<()>>> {
        let backup = &index.backup;
        let root = self.files_root();
        if !valid_id(&backup.id)
            || !backup.has_checksum()
            || ids.is_empty()
            || ids.len() > 64
            || index.directory.parent() != Some(root.as_path())
            || !index
                .directory
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(valid_id)
        {
            return Err(io::Error::other("Invalid file recovery request."));
        }
        let slot = self.vault().join(&backup.id);
        let mut pinned = Vec::with_capacity(ids.len());
        for (position, &i) in ids.iter().enumerate() {
            let entry = index
                .entries
                .get(i)
                .filter(|entry| ordinary_relative(&entry.relative) && !ids[..position].contains(&i))
                .ok_or_else(|| io::Error::other("Choose a file again."))?;
            let source = slot.join("data").join(&entry.relative);
            let destination = if ids.len() == 1 {
                index.destination(i)
            } else {
                index.multi_destination(i)
            }
            .ok_or_else(|| io::Error::other("Invalid filename."))?;
            // Pin every selected source through the full checksum pass and
            // the final copy. A changed sibling invalidates the entire set.
            let parents = guard_parents(&source)?;
            let handle = read_only_handle(&source)?;
            pinned.push((entry, source, destination, parents, handle));
        }
        if !slot_has_data(&slot)? {
            return Err(io::Error::other("Missing data folder."));
        }
        let data = directory(&slot.join("data"), false)?;
        let manifest = read_only_handle(&slot.join("manifest.json"))?;
        self.preflight(&slot, backup, &data, &manifest, false, None)?;

        // Never merge with a previously created directory or replace a file.
        let _restored = ensure_directory(&self.local.join("Unlatch").join("Restored"))?;
        let _files = ensure_directory(&root)?;
        fs::create_dir(&index.directory)?;
        let _out = directory(&index.directory, false)?;
        let mut buffer = vec![0; 64 * 1024];
        Ok(pinned
            .iter()
            .map(|(entry, source, destination, _, _)| {
                let _child = if ids.len() > 1 {
                    let child = destination
                        .parent()
                        .ok_or_else(|| io::Error::other("Invalid destination."))?;
                    fs::create_dir(child)?;
                    Some(directory(child, false)?)
                } else {
                    None
                };
                recovery::require_absent(destination)?;
                copy_new(source, destination)?;
                let file = read_only_handle(destination)?;
                if hash_file(&file, entry.bytes, &mut buffer)? != entry.digest {
                    return Err(io::Error::other(
                        "The copy failed verification. The backup is unchanged.",
                    ));
                }
                Ok(())
            })
            .collect())
    }
}

// Use native copy semantics to preserve Windows zone information. Only the
// default stream is covered by the saved SHA-256 checksum, as for folder moves.
fn copy_new(source: &Path, destination: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::CopyFileW;
    let wide = |p: &Path| {
        r"\\?\"
            .encode_utf16()
            .chain(p.as_os_str().encode_wide())
            .chain([0])
            .collect::<Vec<_>>()
    };
    let source = wide(source);
    let destination = wide(destination);
    // SAFETY: both paths are validated local disk paths, NUL terminated and
    // held alive for this synchronous call. TRUE requests fail-if-exists.
    if unsafe { CopyFileW(source.as_ptr(), destination.as_ptr(), 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selective_recovery_rejects_ambiguous_names_and_unbounded_indexes() {
        let mut index = FileIndex::sample();
        for name in [
            r"..\other",
            r"\root",
            r"C:\abs",
            r"dir\CON.txt",
            "app.exe:stream",
            "a\u{202e}txt.exe",
            "x.",
        ] {
            index.observe(Path::new(name), 0, [0; 32]).unwrap();
        }
        assert_eq!(index.skipped(), 7);
        assert_eq!(index.rows().count(), 2);
        index.name_bytes = 32 * 1024 * 1024;
        assert!(index.observe(Path::new("one"), 0, [0; 32]).is_err());
    }
}
