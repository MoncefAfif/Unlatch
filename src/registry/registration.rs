//! Repair a missing uninstaller's listing, separately from leftover cleanup.
//! The only possible targets are individual, visible HKCU Uninstall children.
use super::{
    Scope,
    tree::{self, Tree},
    vault::Vault,
};
use crate::{
    inventory::{self, Program},
    windows_tools::missing_uninstaller,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io,
    time::{SystemTime, UNIX_EPOCH},
};
use winreg::RegKey;

const ROOTS: [&str; 2] = [
    r"HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    r"HKCU\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
];

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub program: Program,
    pub missing: String,
    digest: [u8; 32],
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Backup {
    pub id: String,
    pub registration: String,
    pub name: String,
    digest: [u8; 32],
}

#[derive(Default)]
pub(crate) struct Report {
    pub entries: Vec<Candidate>,
    pub backups: Vec<Backup>,
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    version: u8,
    id: String,
    registration: String,
    name: String,
    tree: Tree,
}

fn invalid() -> io::Error {
    io::Error::other("The registration or its backup changed. Scan registrations again.")
}

fn parts(registration: &str) -> io::Result<(&str, &str)> {
    let (prefix, name) = registration.rsplit_once('\\').ok_or_else(invalid)?;
    if !ROOTS.contains(&prefix)
        || name.trim() != name
        || name.is_empty()
        || matches!(name, "." | "..")
        || name.contains('/')
        || name.encode_utf16().count() > 255
        || registration
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return Err(invalid());
    }
    Ok((&prefix[5..], name))
}

fn parent(registration: &str, restore: bool) -> io::Result<(RegKey, &str)> {
    let (prefix, name) = parts(registration)?;
    let mut key = Scope::User.hive();
    for part in prefix.split('\\') {
        key = tree::registration_child(&key, part, restore && part == "Uninstall")?;
    }
    Ok((key, name))
}

fn snapshot(id: &str, data: &[u8]) -> io::Result<Snapshot> {
    let stored: Snapshot = serde_json::from_slice(data)?;
    if stored.version != 1
        || stored.id != id
        || stored.name.trim().is_empty()
        || !stored.tree.valid()
    {
        return Err(invalid());
    }
    parts(&stored.registration)?;
    Ok(stored)
}

impl Backup {
    fn from(stored: &Snapshot, data: &[u8]) -> Self {
        Self {
            id: stored.id.clone(),
            name: stored.name.clone(),
            registration: stored.registration.clone(),
            digest: Sha256::digest(data).into(),
        }
    }
}

fn candidate(program: &Program, missing: String, tree: &Tree) -> io::Result<Candidate> {
    Ok(Candidate {
        program: program.clone(),
        missing,
        digest: Sha256::digest(serde_json::to_vec(tree)?).into(),
    })
}

fn read_candidate(app: Program, missing: String) -> io::Result<Option<Candidate>> {
    let (root, name) = parent(&app.id, false)?;
    if !inventory::stale_registration(&tree::registration_child(&root, name, false)?, &app) {
        return Ok(None);
    }
    let tree = tree::read_at(&root, Scope::User.view(), name)?;
    candidate(&app, missing, &tree).map(Some)
}

fn backups(report: &mut Report) -> io::Result<()> {
    let vault = Vault::registrations()?;
    for id in vault.ids_with_warnings(&mut report.warnings)? {
        let item = vault.read(&id).and_then(|data| {
            let stored = snapshot(&id, &data)?;
            Ok(Backup::from(&stored, &data))
        });
        match item {
            Ok(backup) => report.backups.push(backup),
            Err(_) => report
                .warnings
                .push(format!("Could not verify registration backup {id}.")),
        }
    }
    report.backups.sort_unstable_by(|a, b| b.id.cmp(&a.id));
    Ok(())
}

pub(crate) fn scan() -> Report {
    let mut report = Report::default();
    if let Err(e) = backups(&mut report) {
        report
            .warnings
            .push(format!("Could not read registration backups. {e}"));
    }
    match inventory::checked_list() {
        Ok(apps) => {
            for app in apps {
                if let Some(missing) = missing_uninstaller(&app) {
                    match read_candidate(app, missing) {
                        Ok(Some(entry)) => report.entries.push(entry),
                        Ok(None) => (),
                        Err(e) => report
                            .warnings
                            .push(format!("Skipped an unsupported registration. {e}")),
                    }
                }
            }
        }
        Err(e) => report
            .warnings
            .push(format!("Could not check registrations. {e}")),
    }
    report
}

pub(crate) fn remove(entry: &Candidate) -> io::Result<()> {
    let app = &entry.program;
    let prefs = crate::exclusions::current().map_err(io::Error::other)?;
    crate::exclusions::check(prefs.excludes(&app.id) || prefs.protected(app))
        .map_err(io::Error::other)?;
    let (root, name) = parent(&app.id, false)?;
    if !inventory::checked_list()
        .map_err(io::Error::other)?
        .contains(app)
    {
        return Err(invalid());
    }
    backup_then_remove(entry, &root, name, &Vault::registrations()?)
}

fn backup_then_remove(
    entry: &Candidate,
    root: &RegKey,
    name: &str,
    vault: &Vault,
) -> io::Result<()> {
    let app = &entry.program;
    let view = Scope::User.view();
    let tree = tree::read_at(root, view, name)?;
    if parts(&app.id)?.1 != name
        || !inventory::stale_registration(&tree::registration_child(root, name, false)?, app)
        || candidate(app, missing_uninstaller(app).ok_or_else(invalid)?, &tree)? != *entry
    {
        return Err(invalid());
    }

    let id = format!(
        "{:032x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos()
    );
    let stored = Snapshot {
        version: 1,
        id: id.clone(),
        registration: app.id.clone(),
        name: app.name.clone(),
        tree,
    };
    let data = serde_json::to_vec(&stored)?;
    if snapshot(&id, &data)? != stored {
        return Err(invalid());
    }
    vault.save(&id, &data)?;
    let _pin = vault.pin(&id, &data)?;
    if missing_uninstaller(app).as_ref() != Some(&entry.missing) {
        return Err(invalid());
    }
    // The transacted reader rechecks the complete key before deleting it.
    tree::remove_at(root, view, name, &stored.tree)
}

pub(crate) fn restore(backup: &Backup) -> io::Result<()> {
    let (root, name) = parent(&backup.registration, true)?;
    restore_backup(backup, &root, name, &Vault::registrations()?)
}

fn restore_backup(backup: &Backup, root: &RegKey, name: &str, vault: &Vault) -> io::Result<()> {
    let data = vault.read(&backup.id)?;
    let stored = snapshot(&backup.id, &data)?;
    if parts(&stored.registration)?.1 != name || Backup::from(&stored, &data) != *backup {
        return Err(invalid());
    }
    let _pin = vault.pin(&backup.id, &data)?;
    // The transaction fails unless the entire key is newly created.
    tree::restore_at(root, Scope::User.view(), name, &stored.tree)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_only_the_reviewed_fixture_and_restores_once() {
        // Deliberately outside the actual Uninstall tree. The helpers receive
        // only a disposable Software child and a temporary backup vault.
        crate::registry::vault::tests::fixture(|vault| {
            let fixture = tree::tests::Fixture::new();
            let root = tree::registration_child(&Scope::User.hive(), "SOFTWARE", true).unwrap();
            let name = &fixture.0;
            let missing = std::env::temp_dir()
                .join(format!("{name}.exe"))
                .display()
                .to_string();
            let app = Program {
                name: "Fixture".into(),
                per_user: true,
                id: format!(r"{}\{name}", ROOTS[0]),
                command: format!("\"{missing}\" /remove"),
                ..Default::default()
            };
            let key = root
                .open_subkey_with_flags(name, winreg::enums::KEY_SET_VALUE)
                .unwrap();
            key.set_value("DisplayName", &app.name).unwrap();
            key.set_value("UninstallString", &app.command).unwrap();
            drop(key);
            let read = || tree::read_at(&root, Scope::User.view(), name);
            let expected = read().unwrap();
            let entry = candidate(&app, missing, &expected).unwrap();
            let mut changed = entry.clone();
            changed.digest[0] ^= 1;
            assert!(backup_then_remove(&changed, &root, name, vault).is_err());
            assert!(vault.ids().unwrap().is_empty());
            assert_eq!(read().unwrap(), expected);
            backup_then_remove(&entry, &root, name, vault).unwrap();
            assert_eq!(read().unwrap_err().kind(), io::ErrorKind::NotFound);
            let id = vault.ids().unwrap().pop().unwrap();
            let data = vault.read(&id).unwrap();
            let backup = Backup::from(&snapshot(&id, &data).unwrap(), &data);
            let mut stale = backup.clone();
            stale.digest[0] ^= 1;
            assert!(restore_backup(&stale, &root, name, vault).is_err());
            restore_backup(&backup, &root, name, vault).unwrap();
            assert!(restore_backup(&backup, &root, name, vault).is_err());
            assert_eq!(read().unwrap(), expected);
        });
    }

    #[test]
    fn restricts_registration_scope_and_child_depth() {
        for root in ROOTS {
            assert!(parts(&format!(r"{root}\Test")).is_ok());
            for s in ["", ".", "..", " Sub", r"One\Two", "One/Two", "A\0B"] {
                assert!(parts(&format!(r"{root}\{s}")).is_err());
            }
        }
        assert!(parts(&format!("{}\\X", ROOTS[0].replace("HKCU", "HKLM"))).is_err());
        assert!(parts(r"HKCU\SOFTWARE\Test").is_err());
    }

    #[test]
    fn validates_registration_backup_identity_and_location() {
        let mut s = serde_json::json!({"version":1,"name":"Test","id":"id","registration":format!("{}\\Test",ROOTS[0]),"tree":{"values":{},"children":{}}});
        let data = serde_json::to_vec(&s).unwrap();
        assert!(snapshot("id", &data).is_ok());
        assert!(snapshot("wrong", &data).is_err());
        s["registration"] = serde_json::json!(r"HKCU\SOFTWARE\Other");
        assert!(snapshot("id", &serde_json::to_vec(&s).unwrap()).is_err());
    }

    #[test]
    #[ignore = "Reads the current user's installed apps and backup metadata"]
    fn registration_scan_is_read_only() {
        let report = scan();
        for entry in report.entries {
            assert!(parts(&entry.program.id).is_ok());
            assert_eq!(missing_uninstaller(&entry.program), Some(entry.missing));
        }
    }
}
