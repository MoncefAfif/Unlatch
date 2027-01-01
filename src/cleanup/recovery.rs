//! A preview never creates folders. Confirmation repeats the integrity check,
//! pins the destination parents and renames only into a previously unused path.
use super::*;
use crate::recovery_tools::Preview;

pub(crate) struct RestorePreview {
    pub backup: Backup,
    pub files: Preview,
    pub conflict: Option<String>,
    pub destination: PathBuf,
}

pub(crate) fn restore_preview(backup: Backup) -> Result<RestorePreview, String> {
    Roots::current()
        .and_then(|roots| roots.restore_preview(backup))
        .map_err(|e| e.to_string())
}

pub(crate) fn restore_aside(backup: &Backup, destination: &Path) -> Result<(), String> {
    Roots::current()
        .and_then(|roots| roots.restore_to(backup, Some(destination)))
        .map_err(|e| e.to_string())
}

// Never follow a link, even a dangling one, to decide whether a name is free.
pub(super) fn require_absent(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "The destination already exists. Nothing was overwritten.",
        )),
    }
}

impl Roots {
    // Keep recovered data out of the reinstalled app's directory tree, even
    // when the backup is only a cache subfolder. No user-controlled leaf names.
    pub(super) fn restored_folder(&self, id: &str) -> PathBuf {
        self.local.join("Unlatch").join("Restored").join(id)
    }

    pub(super) fn check_destination(&self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing destination parent."))?;
        let root = [&self.local, &self.roaming]
            .into_iter()
            .find(|r| parent.starts_with(r))
            .ok_or_else(|| io::Error::other("Invalid AppData root."))?;
        let mut guards = guard_path(root)?;
        let mut current = root.clone();
        for component in parent
            .strip_prefix(root)
            .map_err(io::Error::other)?
            .components()
        {
            let Component::Normal(name) = component else {
                return Err(io::Error::other("Unexpected restore parent."));
            };
            current.push(name);
            match directory(&current, false) {
                Ok(handle) => guards.push(handle),
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e),
            }
        }
        require_absent(path)
    }

    pub(super) fn restore_preview(&self, backup: Backup) -> io::Result<RestorePreview> {
        if !valid_id(&backup.id) {
            return Err(io::Error::other("Invalid backup ID."));
        }
        let slot = self.vault().join(&backup.id);
        let _slot = guard_path(&slot)?;
        if !slot_has_data(&slot)? {
            return Err(io::Error::other("Missing data folder."));
        }
        let data = directory(&slot.join("data"), false)?;
        let manifest = read_only_handle(&slot.join("manifest.json"))?;
        let mut files = Preview::default();
        self.preflight(
            &slot,
            &backup,
            &data,
            &manifest,
            false,
            Some(Observation::Sample(&mut files)),
        )?;
        let conflict = self
            .check_destination(&backup.original)
            .err()
            .map(|e| e.to_string());
        let destination = if conflict.is_some() {
            let new_folder = self.restored_folder(&backup.id);
            self.check_destination(&new_folder).map_err(|e| {
                io::Error::other(format!(
                    "The original path is unavailable. Cannot restore to {} either. {e}",
                    new_folder.display()
                ))
            })?;
            new_folder
        } else {
            backup.original.clone()
        };
        Ok(RestorePreview {
            backup,
            files,
            conflict,
            destination,
        })
    }
}
