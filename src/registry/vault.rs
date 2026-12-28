//! Automatic registry backups live separately from removable folder quarantine.
//! DPAPI protects their contents for the current user, with each file bound to
//! its backup ID. No cleartext snapshot is written, even temporarily.
use crate::cleanup::{ensure_directory, guard_path, known_folder};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::PathBuf,
    ptr,
    sync::OnceLock,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_READ, GetDriveTypeW, GetFileInformationByHandle,
    },
    System::WindowsProgramming::DRIVE_FIXED,
    UI::Shell::CSIDL_LOCAL_APPDATA,
};

const MAX_PLAIN: usize = 32 * 1024 * 1024;
const MAX_SEALED: usize = MAX_PLAIN + 64 * 1024;

pub(super) struct Vault {
    local: PathBuf,
    registrations: bool,
    // A file handle alone would not protect against renaming a parent.
    pinned_parents: OnceLock<Vec<File>>,
}

fn check_id(id: &str) -> io::Result<()> {
    if id.len() == 32 && id.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(())
    } else {
        Err(io::Error::other("Invalid registry backup ID."))
    }
}

fn check_size(size: u64, limit: usize) -> io::Result<()> {
    if size == 0 || size > limit as u64 {
        return Err(io::Error::other("Invalid registry backup size."));
    }
    Ok(())
}

impl Vault {
    pub(super) fn current() -> io::Result<Self> {
        Self::new(known_folder(CSIDL_LOCAL_APPDATA)?)
    }

    pub(super) fn registrations() -> io::Result<Self> {
        let mut vault = Self::current()?;
        vault.registrations = true;
        Ok(vault)
    }

    fn new(local: PathBuf) -> io::Result<Self> {
        let root: Vec<u16> = local
            .ancestors()
            .last()
            .ok_or_else(|| io::Error::other("Missing AppData drive."))?
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        // SAFETY: only a NUL-terminated drive root is passed to Windows.
        if root.len() != 4
            || root[1] != b':' as u16
            || root[2] != b'\\' as u16
            || unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED
        {
            return Err(io::Error::other(
                "Registry backups require a local fixed drive.",
            ));
        }
        Ok(Self {
            local,
            registrations: false,
            pinned_parents: OnceLock::new(),
        })
    }

    pub(super) fn directory(&self) -> PathBuf {
        self.local.join("Unlatch").join(if self.registrations {
            "RegistrationBackups"
        } else {
            "RegistryBackups"
        })
    }

    fn path(&self, id: &str) -> io::Result<PathBuf> {
        check_id(id)?;
        Ok(self.directory().join(format!("{id}.ulreg")))
    }

    #[cfg(test)]
    pub(super) fn ids(&self) -> io::Result<Vec<String>> {
        self.ids_with_warnings(&mut vec![])
    }

    pub(super) fn ids_with_warnings(&self, warnings: &mut Vec<String>) -> io::Result<Vec<String>> {
        let dir = self.directory();
        let _guards = match guard_path(&dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            other => other?,
        };
        let mut ids = Vec::new();
        for item in fs::read_dir(dir)? {
            let item = match item {
                Ok(item) => item,
                Err(e) => {
                    warnings.push(format!(
                        "Cannot read a registry backup directory entry. {e}"
                    ));
                    continue;
                }
            };
            let file = item.file_name();
            let name = file.to_string_lossy();
            if let Some(id) = name.strip_suffix(".ulreg")
                && check_id(id).is_ok()
            {
                // Include damaged backups here so the caller can report them.
                // Only the guarded reader below may access file contents.
                ids.push(id.to_owned());
            } else if name.to_ascii_lowercase().ends_with(".ulreg") {
                warnings.push(format!("Unrecognized registry backup filename {name:?}."));
            }
        }
        ids.sort_unstable_by(|a, b| b.cmp(a));
        Ok(ids)
    }

    pub(super) fn save(&self, id: &str, data: &[u8]) -> io::Result<()> {
        let path = self.path(id)?;
        check_size(data.len() as u64, MAX_PLAIN)?;
        let encrypted = self.dpapi(id, data, true)?;
        let _parents = guard_path(&self.local)?;
        let _unlatch = ensure_directory(&self.local.join("Unlatch"))?;
        let _backups = ensure_directory(&self.directory())?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        file.write_all(&encrypted)?;
        file.sync_all()?;
        drop(file);
        self.pin(id, data)?;
        Ok(())
    }

    fn verified_read(&self, id: &str) -> io::Result<(File, Vec<u8>)> {
        let path = self.path(id)?;
        let _parents = guard_path(&self.directory())?;
        let file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let meta = file.metadata()?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file remains open and info is valid writable storage.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if !meta.is_file()
            || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || info.nNumberOfLinks != 1
        {
            return Err(io::Error::other(
                "Expected a regular, unlinked registry backup.",
            ));
        }
        check_size(meta.len(), MAX_SEALED)?;
        let mut encrypted = vec![0; meta.len() as usize];
        (&file).read_exact(&mut encrypted)?;
        let plain = self.dpapi(id, &encrypted, false).map_err(|_| {
            io::Error::new(io::ErrorKind::InvalidData,
                "Windows could not decrypt this backup. Check the file and original Windows account.")
        })?;
        Ok((file, plain))
    }

    pub(super) fn read(&self, id: &str) -> io::Result<Vec<u8>> {
        self.verified_read(id).map(|(_, data)| data)
    }

    /// Retain this handle and the Vault until the registry transaction ends.
    pub(super) fn pin(&self, id: &str, expected: &[u8]) -> io::Result<File> {
        if self.pinned_parents.get().is_none() {
            let _ = self.pinned_parents.set(guard_path(&self.directory())?);
        }
        let (file, actual) = self.verified_read(id)?;
        if actual != expected {
            return Err(io::Error::other("The registry backup failed verification."));
        }
        Ok(file)
    }
}

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    }
}

impl Vault {
    fn dpapi(&self, id: &str, data: &[u8], protect: bool) -> io::Result<Vec<u8>> {
        let kind = if self.registrations {
            "RegistrationBackup"
        } else {
            "RegistryBackup"
        };
        crypt(&format!("Unlatch.{kind}.v1/{id}"), data, protect)
    }
}

pub(crate) fn crypt(context: &str, data: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    check_size(
        data.len() as u64,
        if protect { MAX_PLAIN } else { MAX_SEALED },
    )?;
    let input = blob(data);
    let entropy = blob(context.as_bytes());
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI reads the length-delimited inputs only during this call.
    // Sizes are bounded before conversion to DWORD. Request no UI or machine scope.
    let ok = unsafe {
        if protect {
            CryptProtectData(
                &input,
                ptr::null(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                &entropy,
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if out.pbData.is_null() {
        return Err(io::Error::other("Windows returned no protected data."));
    }
    let limit = if protect { MAX_SEALED } else { MAX_PLAIN };
    let result = check_size(u64::from(out.cbData), limit).map(|()| {
        // SAFETY: on success DPAPI allocates cbData bytes until LocalFree below.
        unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() }
    });
    // SAFETY: only DPAPI owns the original allocation. The result is a copy.
    unsafe { LocalFree(out.pbData.cast()) };
    result
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const ID: &str = "0123456789abcdef0123456789abcdef";
    const LATER: &str = "1123456789abcdef0123456789abcdef";
    const DATA: &[u8] = b"disposable test fixture: saved application settings";

    pub(in crate::registry) fn fixture(test: impl FnOnce(&Vault)) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base =
            std::env::temp_dir().join(format!("unlatch-vault-{}-{stamp}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let vault = Vault::new(base.clone()).unwrap();
        test(&vault);
        drop(vault);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn encrypted_backups_are_verified_and_pinned() {
        fixture(|vault| {
            assert!(vault.ids().unwrap().is_empty());
            vault.save(ID, DATA).unwrap();
            let path = vault.path(ID).unwrap();
            assert!(
                !fs::read(&path)
                    .unwrap()
                    .windows(DATA.len())
                    .any(|w| w == DATA)
            );
            assert!(vault.save(ID, b"overwrite").is_err());
            assert_eq!(vault.read(ID).unwrap(), DATA);
            assert!(vault.pin(ID, b"changed").is_err());
            let pinned = vault.pin(ID, DATA).unwrap();
            assert!(OpenOptions::new().write(true).open(&path).is_err());
            assert!(fs::remove_file(&path).is_err());
            drop(pinned);
            vault.save(LATER, DATA).unwrap();
            assert_eq!(vault.ids().unwrap(), [LATER, ID]);
        });
    }

    #[test]
    fn registration_and_leftover_backups_are_isolated() {
        fixture(|vault| {
            let mut registrations = Vault::new(vault.local.clone()).unwrap();
            registrations.registrations = true;
            vault.save(ID, DATA).unwrap();
            assert_eq!(
                registrations.read(ID).unwrap_err().kind(),
                io::ErrorKind::NotFound
            );
            registrations.save(ID, b"registration fixture").unwrap();
            assert_eq!(registrations.read(ID).unwrap(), b"registration fixture");
            fs::copy(vault.path(ID).unwrap(), registrations.path(ID).unwrap()).unwrap();
            assert!(registrations.read(ID).is_err());
            assert_eq!(vault.read(ID).unwrap(), DATA);
        });
    }

    #[test]
    fn reject_swapped_modified_and_linked_files() {
        fixture(|vault| {
            vault.save(ID, DATA).unwrap();
            let path = vault.path(ID).unwrap();
            fs::copy(&path, vault.path(LATER).unwrap()).unwrap();
            assert!(vault.read(LATER).is_err());
            fs::hard_link(&path, vault.directory().join("extra-link")).unwrap();
            assert!(vault.read(ID).is_err());
            fs::remove_file(vault.directory().join("extra-link")).unwrap();
            fs::write(path, b"invalid ciphertext").unwrap();
            assert!(vault.read(ID).is_err());
        });
    }

    #[test]
    fn no_paths_or_invalid_ids() {
        for id in [
            "",
            "..",
            r"..\escape",
            &ID.to_uppercase(),
            &format!("{ID}.ulreg"),
        ] {
            assert!(check_id(id).is_err());
        }
        assert!(check_size(MAX_PLAIN as u64 + 1, MAX_PLAIN).is_err());
        assert!(check_size(0, MAX_PLAIN).is_err());
    }
}
