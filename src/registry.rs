//! Exact-name cleanup only. The UI receives counts and a fingerprint, never
//! the registry value data. Both cleanup and restore recheck their inputs.
pub(crate) mod registration;
mod tree;
pub(crate) mod vault;

use crate::{cleanup, inventory::Program};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io,
    time::{SystemTime, UNIX_EPOCH},
};
use tree::Tree;
use vault::Vault;
use winreg::{RegKey, enums::*};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Scope {
    User,
    Machine64,
    Machine32,
}

impl Scope {
    fn hive(self) -> RegKey {
        RegKey::predef(if self == Self::User {
            HKEY_CURRENT_USER
        } else {
            HKEY_LOCAL_MACHINE
        })
    }
    fn view(self) -> u32 {
        if self == Self::Machine32 {
            KEY_WOW64_32KEY
        } else {
            KEY_WOW64_64KEY
        }
    }
    fn path(self, name: &str) -> String {
        let root = if self == Self::User { "HKCU" } else { "HKLM" };
        let extra = match self {
            Self::Machine32 => "  (32-bit view)",
            Self::Machine64 => "  (64-bit view)",
            Self::User => "",
        };
        format!(r"{root}\Software\{name}{extra}")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    name: String,
    scope: Scope,
    digest: [u8; 32],
    keys: usize,
    values: usize,
}

impl Item {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn path(&self) -> String {
        self.scope.path(&self.name)
    }
    pub(crate) fn machine32(&self) -> bool {
        self.scope == Scope::Machine32
    }
    pub(crate) fn exclusion_key(&self) -> String {
        let hive = if self.scope == Scope::User {
            "HKCU"
        } else {
            "HKLM"
        };
        format!(r"{hive}\Software\{}", self.name)
    }
    pub fn summary(&self) -> String {
        format!(
            "{} subkeys    ·    {} values",
            self.keys.saturating_sub(1),
            self.values
        )
    }
    fn describe(scope: Scope, name: &str, tree: &Tree) -> io::Result<Self> {
        let (keys, values) = tree.counts();
        let digest = Sha256::digest(serde_json::to_vec(tree)?).into();
        Ok(Self {
            name: name.into(),
            scope,
            digest,
            keys,
            values,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    pub id: String,
    pub item: Item,
    pub created: u64,
    pub(crate) session: Option<u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<u64>,
    id: String,
    scope: Scope,
    name: String,
    tree: Tree,
}

impl Snapshot {
    fn validate(&self, id: &str) -> io::Result<Backup> {
        if self.version != 1 || self.id != id || !eligible(&self.name) || !self.tree.valid() {
            return Err(io::Error::other("Unsupported registry backup."));
        }
        let nanos = u128::from_str_radix(id, 16).map_err(io::Error::other)?;
        Ok(Backup {
            id: self.id.clone(),
            session: self.session,
            item: Item::describe(self.scope, &self.name, &self.tree)?,
            created: (nanos / 1_000_000_000)
                .try_into()
                .map_err(io::Error::other)?,
        })
    }
}

// HKCU and HKLM Software both contain shared OS and publisher namespaces.
// Do not accept subpaths, aliases, bidi controls or known shared names.
pub(crate) fn eligible(name: &str) -> bool {
    const SHARED: &[&str] = &[
        "classes",
        "policies",
        "clients",
        "registeredapplications",
        "wow6432node",
        "wowaa32node",
        "odbc",
        "installer",
        "microsoft shared",
        "mozilla.org",
        "group policy",
        "defaultuser",
        "description",
        "defaulticon",
        "dllhost",
        "drivers",
        "oem",
        "asprotect",
        "active setup",
        "environment",
        "security",
        "file associations",
        "internet explorer",
        "internet settings",
        "office",
        "currentversion",
        "services",
        "uninstall",
        "printers",
        "adobe systems",
        "networklist",
        "windows defender",
        "software",
        "appdata",
        "chromium",
        "windows portable devices",
        "appmodel",
        "component based servicing",
        "registered applications",
        "windowsupdate",
        "wine",
        "oracle",
        "vendor",
        "sysinternals",
        "nvidia corporation",
        "intel corporation",
        "installshield",
        "realtek",
        "valve",
        "dell",
        "hewlett-packard",
        "lenovo",
        "vmware, inc.",
    ];
    let folded = name.to_uppercase().to_lowercase();
    let hidden=name.chars().any(|c| matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'));
    cleanup::dedicated(name)
        && cleanup::dedicated(&folded)
        && !name.starts_with(['.', '{'])
        && !hidden
        && !SHARED.contains(&folded.as_str())
}

fn publisher_match(name: &str, publisher: &str) -> bool {
    let lower = publisher.trim().to_lowercase();
    lower
        .strip_prefix(&name.to_lowercase())
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '.', ',']))
}

fn allowed(app: &Program, installed: &[Program]) -> bool {
    let name = cleanup::app_folder(&app.name);
    eligible(name)
        && !publisher_match(name, &app.publisher)
        && !installed
            .iter()
            .any(|p| publisher_match(name, &p.publisher))
}

pub fn scan(app: &Program, installed: &[Program]) -> (Vec<Item>, Vec<String>) {
    let mut items = vec![];
    let mut warnings = vec![];
    if !allowed(app, installed) {
        warnings.push("This name is shared, protected or unsuitable for registry cleanup.".into());
        return (items, warnings);
    }
    let name = cleanup::app_folder(&app.name);
    for scope in [Scope::User, Scope::Machine64, Scope::Machine32] {
        match tree::read(scope, name).and_then(|tree| Item::describe(scope, name, &tree)) {
            Ok(item) => items.push(item),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => warnings.push(format!("Skipped {}. {e}", scope.path(name))),
        }
    }
    (items, warnings)
}

pub fn remove(app: &Program, installed: &[Program], item: &Item) -> Result<(), String> {
    let prefs = crate::exclusions::current()?;
    crate::exclusions::check(prefs.excludes(&item.exclusion_key()) || prefs.protected(app))?;
    if !allowed(app, installed) || item.name != cleanup::app_folder(&app.name) {
        return Err("This key is protected or does not match the scan.".into());
    }
    let vault = Vault::current().map_err(|e| format!("Cannot access registry backups. {e}"))?;
    backup_then_remove(&vault, item)
}

fn backup_then_remove(vault: &Vault, item: &Item) -> Result<(), String> {
    let data = tree::read(item.scope, &item.name)
        .map_err(|e| format!("Cannot recheck the registry key. {e}"))?;
    if Item::describe(item.scope, &item.name, &data).map_err(|e| e.to_string())? != *item {
        return Err("The key changed since the scan. Scan again before removing it.".into());
    }
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    let id = format!("{:032x}", time.as_nanos());
    let snapshot = Snapshot {
        version: 1,
        session: Some(crate::recovery_tools::current_session()),
        scope: item.scope,
        name: item.name.clone(),
        tree: data,
        id: id.clone(),
    };
    let encoded = serde_json::to_vec(&snapshot).map_err(|e| e.to_string())?;
    // Prove that the exact bytes we plan to save can be restored before any
    // mutation. Re-read the encrypted file and hold it open through commit.
    let verified: Snapshot = serde_json::from_slice(&encoded).map_err(|e| e.to_string())?;
    if verified.validate(&id).map_err(|e| e.to_string())?.item != *item {
        return Err("Could not verify the registry backup. The key was kept.".into());
    }
    let _pin = vault
        .save(&id, &encoded)
        .and_then(|_| vault.pin(&id, &encoded))
        .map_err(|e| format!("Backup verification failed. The key was kept. {e}"))?;
    tree::remove(item.scope, &item.name, &snapshot.tree)
        .map_err(|e| format!("Registry removal failed. The backup is in Recovery. {e}"))
}

fn load(vault: &Vault, id: &str) -> io::Result<(Backup, Tree)> {
    let bytes = vault.read(id)?;
    decode(id, &bytes)
}

fn decode(id: &str, bytes: &[u8]) -> io::Result<(Backup, Tree)> {
    // Detailed JSON errors can include registry data from inside the backup.
    let snapshot: Snapshot = serde_json::from_slice(bytes).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid registry backup format.",
        )
    })?;
    Ok((snapshot.validate(id)?, snapshot.tree))
}

pub fn show_storage() -> Result<(), String> {
    let vault = Vault::current().map_err(|e| e.to_string())?;
    cleanup::show_storage_folder(&vault.directory())
}

pub fn backups() -> io::Result<(Vec<Backup>, Vec<String>)> {
    backups_from(&Vault::current()?)
}

fn backups_from(vault: &Vault) -> io::Result<(Vec<Backup>, Vec<String>)> {
    let mut records = vec![];
    let mut warnings = vec![];
    for id in vault.ids_with_warnings(&mut warnings)? {
        match load(vault, &id) {
            Ok((backup, _)) => records.push(backup),
            Err(e) => warnings.push(format!("Cannot verify {id}.ulreg. {e}")),
        }
    }
    Ok((records, warnings))
}

/// Verify both the encrypted payload and destination without creating a key.
/// Restoration repeats those checks and commits using the registry transaction.
pub(crate) fn check_restore(backup: &Backup) -> Result<(), String> {
    let vault = Vault::current().map_err(|e| e.to_string())?;
    let (record, _) = load(&vault, &backup.id)
        .map_err(|e| format!("Could not verify this registry backup. {e}"))?;
    if &record != backup {
        return Err("Registry backup changed. Refresh Recovery.".into());
    }
    tree::check_destination(record.item.scope, &record.item.name).map_err(|e| e.to_string())
}

pub fn restore(backup: &Backup) -> Result<(), String> {
    let vault = Vault::current().map_err(|e| e.to_string())?;
    restore_from(&vault, backup)
}

fn restore_from(vault: &Vault, backup: &Backup) -> Result<(), String> {
    let encoded = vault
        .read(&backup.id)
        .map_err(|e| format!("Could not open this registry backup. {e}"))?;
    let (record, tree) = decode(&backup.id, &encoded)
        .map_err(|e| format!("Could not verify this registry backup. {e}"))?;
    if &record != backup {
        return Err("Registry backup changed. Refresh Recovery.".into());
    }
    let _pin = vault
        .pin(&backup.id, &encoded)
        .map_err(|e| format!("Could not protect the registry backup during restore. {e}"))?;
    tree::restore(record.item.scope, &record.item.name, &tree)
        .map_err(|e| format!("Registry restore needs attention. {e}"))
}

#[cfg(any(test, feature = "preview"))]
pub fn example() -> Backup {
    Backup {
        session: None,
        id: "00000000000000000000000000000000".into(),
        item: Item {
            name: "Alpine Studio".into(),
            scope: Scope::User,
            digest: [0; 32],
            keys: 4,
            values: 17,
        },
        created: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            - 7200,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backup_diagnostics_identify_bad_files_without_exposing_snapshot_fields() {
        vault::tests::fixture(|vault| {
            let bad = "00000000000000000000000000000001";
            let unreadable = "00000000000000000000000000000002";
            vault
                .save(bad, br#"{"version":"confidential-value"}"#)
                .unwrap();
            let path = vault.directory().join(format!("{unreadable}.ulreg"));
            std::fs::write(&path, b"invalid ciphertext").unwrap();
            std::fs::write(vault.directory().join("renamed.ulreg"), b"keep").unwrap();
            let (items, warnings) = backups_from(vault).unwrap();
            assert!(items.is_empty());
            assert_eq!(warnings.len(), 3);
            let detail = warnings.join("\n");
            assert!(detail.contains(&format!("{bad}.ulreg. Invalid registry backup format")));
            assert!(detail.contains(&format!("{unreadable}.ulreg. Windows could not decrypt")));
            assert!(detail.contains("renamed.ulreg"));
            assert!(!detail.contains("confidential-value"));
            assert_eq!(std::fs::read(path).unwrap(), b"invalid ciphertext");
        });
    }

    #[test]
    fn verified_backup_is_required_and_recovery_survives_restart() {
        vault::tests::fixture(|vault| {
            let source = tree::tests::Fixture::new();
            let scope = Scope::User;
            let tree = tree::read(scope, &source.0).unwrap();
            let item = Item::describe(scope, &source.0, &tree).unwrap();
            assert_eq!(
                tree::check_destination(scope, &source.0)
                    .unwrap_err()
                    .kind(),
                io::ErrorKind::AlreadyExists
            );
            // Deliberately make the dedicated backup location unusable.
            let dir = vault.directory();
            std::fs::create_dir(dir.parent().unwrap()).unwrap();
            std::fs::write(&dir, b"blocked").unwrap();
            assert!(backup_then_remove(vault, &item).is_err());
            assert_eq!(tree::read(scope, &source.0).unwrap(), tree);
            std::fs::remove_file(dir).unwrap();
            let mut stale = item.clone();
            stale.digest[0] ^= 1;
            assert!(backup_then_remove(vault, &stale).is_err());
            assert!(vault.ids().unwrap().is_empty());
            backup_then_remove(vault, &item).unwrap();
            tree::check_destination(scope, &source.0).unwrap();
            assert_eq!(
                tree::read(scope, &source.0).unwrap_err().kind(),
                io::ErrorKind::NotFound
            );
            let ids = vault.ids().unwrap();
            assert_eq!(ids.len(), 1);
            let (record, data) = load(vault, &ids[0]).unwrap();
            assert!(record.session.is_some());
            let mut old: Snapshot =
                serde_json::from_slice(&vault.read(&record.id).unwrap()).unwrap();
            old.session = None;
            let bytes = serde_json::to_vec(&old).unwrap();
            let (legacy, _) = decode(&record.id, &bytes).unwrap();
            assert!(legacy.session.is_none());
            assert_eq!(record.item, legacy.item);
            assert_eq!(record.item, item);
            assert_eq!(tree, data);
            std::fs::write(
                vault
                    .directory()
                    .join("00000000000000000000000000000000.ulreg"),
                b"",
            )
            .unwrap();
            let (verified, issues) = backups_from(vault).unwrap();
            assert_eq!(verified, std::slice::from_ref(&record));
            assert_eq!(issues.len(), 1);
            assert!(issues[0].contains("Invalid registry backup size"));
            restore_from(vault, &record).unwrap();
            assert!(restore_from(vault, &record).is_err());
            assert_eq!(tree::read(scope, &source.0).unwrap(), tree);
            tree::remove(scope, &source.0, &tree).unwrap();
        });
    }

    #[test]
    #[ignore = "disposable HKCU and encrypted backup timings"]
    fn bench_registry() {
        vault::tests::fixture(|vault| {
            let source = tree::tests::Fixture::new();
            let scope = Scope::User;
            let tree = tree::read(scope, &source.0).unwrap();
            let item = Item::describe(scope, &source.0, &tree).unwrap();
            for i in -5i32..31 {
                let start = std::time::Instant::now();
                backup_then_remove(vault, &item).unwrap();
                let remove = start.elapsed().as_micros();
                let (record, _) = load(vault, &vault.ids().unwrap()[0]).unwrap();
                let start = std::time::Instant::now();
                restore_from(vault, &record).unwrap();
                let recover = start.elapsed().as_micros();
                assert_eq!(tree::read(scope, &source.0).unwrap(), tree);
                if i >= 0 {
                    println!("UNLATCH_BENCH,registry_remove,{i},{remove}");
                    println!("UNLATCH_BENCH,registry_restore,{i},{recover}");
                }
            }
            tree::remove(scope, &source.0, &tree).unwrap();
        });
    }

    #[test]
    fn reject_shared_and_ambiguous_registry_roots() {
        for name in [
            r"Company\Program",
            r"..\Other",
            "Classes",
            "Microſoft",
            "Polıcıes",
            "Policies",
            "MicroSoft",
            "Windows",
            "WOW6432Node",
            "Unlatch",
            "Com1",
            "App.",
            "App\u{202e}",
            "ODBC",
        ] {
            assert!(!eligible(name), "{name}");
        }
        assert!(eligible("Alpine Studio"));
        assert!(publisher_match("Acme", "ACME, Inc."));
        assert!(!publisher_match("Acme", "AcmeSuite"));
    }
}
