//! Bounded, lossless snapshots of one Software child. The caller stores and
//! checks a durable backup before asking us to start a removal transaction.
use super::Scope;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io, mem::size_of, ptr};
use windows_sys::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        System::Registry::{NtCreateKeyTransacted, NtDeleteKey, NtOpenKeyTransactedEx},
    },
    Win32::{
        Foundation::{
            ERROR_FILE_NOT_FOUND, OBJ_CASE_INSENSITIVE, OBJ_OPENLINK, RtlNtStatusToDosError,
            UNICODE_STRING,
        },
        Storage::FileSystem::DELETE,
        System::Registry::{
            KEY_CREATE_SUB_KEY, KEY_READ, KEY_SET_VALUE, REG_CREATED_NEW_KEY, REG_LINK,
            REG_OPTION_OPEN_LINK, REG_QWORD, RegEnumValueW, RegQueryValueExW, RegSetValueExW,
        },
    },
};
use winreg::{RegKey, transaction::Transaction};

const MAX_DEPTH: usize = 24;
const MAX_KEYS: usize = 1024;
const MAX_VALUES: usize = 4096;
const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Tree {
    values: BTreeMap<String, Value>,
    children: BTreeMap<String, Tree>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Value {
    kind: u32,
    raw: Vec<u8>,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Unsupported, linked or oversized registry tree.",
    )
}

fn component(name: &str) -> bool {
    !name.is_empty()
        && !matches!(name, "." | "..")
        && name.encode_utf16().count() <= 255
        && !name.contains(['\\', '/'])
        && !name.chars().any(char::is_control)
}

#[derive(Default)]
struct Budget {
    keys: usize,
    values: usize,
    bytes: usize,
}

impl Budget {
    fn enter(&mut self, depth: usize, name: &str) -> io::Result<()> {
        self.keys += 1;
        self.bytes += name.len();
        if depth >= MAX_DEPTH || self.keys > MAX_KEYS || self.bytes > MAX_BYTES || !component(name)
        {
            return Err(invalid());
        }
        Ok(())
    }

    fn add(&mut self, name: &str, value: &Value) -> io::Result<()> {
        self.values += 1;
        self.bytes += name.len() + value.raw.len();
        if self.values > MAX_VALUES
            || self.bytes > MAX_BYTES
            || name.contains('\0')
            || name.encode_utf16().count() > 16383
            || name.eq_ignore_ascii_case("SymbolicLinkValue")
            || value.kind == REG_LINK
            || value.kind > REG_QWORD
        {
            return Err(invalid());
        }
        Ok(())
    }
}

impl Tree {
    fn check(&self, depth: usize, name: &str, budget: &mut Budget) -> io::Result<()> {
        budget.enter(depth, name)?;
        for (name, value) in &self.values {
            budget.add(name, value)?;
        }
        for (name, tree) in &self.children {
            tree.check(depth + 1, name, budget)?;
        }
        Ok(())
    }

    pub(super) fn valid(&self) -> bool {
        self.check(0, "root", &mut Budget::default()).is_ok()
    }

    pub(super) fn counts(&self) -> (usize, usize) {
        self.children
            .values()
            .fold((1, self.values.len()), |(keys, values), tree| {
                let (k, v) = tree.counts();
                (keys + k, values + v)
            })
    }
}

fn reject_link(key: &RegKey) -> io::Result<()> {
    // Link keys can hide their target from enumeration. Inspect the reserved
    // value explicitly before walking children, without reading target data.
    // SAFETY: the key is live, the name is terminated, and all outputs are optional.
    let rc = unsafe {
        RegQueryValueExW(
            key.raw_handle(),
            windows_sys::core::w!("SymbolicLinkValue"),
            ptr::null(),
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    match rc {
        ERROR_FILE_NOT_FOUND => Ok(()),
        0 => Err(invalid()),
        _ => Err(io::Error::from_raw_os_error(rc as i32)),
    }
}

fn software(scope: Scope, access: u32) -> io::Result<RegKey> {
    let key = scope.hive().open_subkey_with_options_flags(
        "Software",
        REG_OPTION_OPEN_LINK,
        scope.view() | KEY_READ | access,
    )?;
    reject_link(&key)?;
    Ok(key)
}

fn nt_result(status: i32) -> io::Result<()> {
    if status < 0 {
        // SAFETY: conversion from an NTSTATUS, with no pointers.
        return Err(io::Error::from_raw_os_error(
            unsafe { RtlNtStatusToDosError(status) } as i32,
        ));
    }
    Ok(())
}

// RegOpenKeyTransactedW reserves its options argument. The native API lets
// us open a single relative component with REG_OPTION_OPEN_LINK and apply
// mutations to that handle rather than resolving the name again.
fn transacted(
    parent: &RegKey,
    name: &str,
    tx: &Transaction,
    view: u32,
    create: bool,
) -> io::Result<RegKey> {
    if !component(name) {
        return Err(invalid());
    }
    let mut words: Vec<u16> = name.encode_utf16().collect();
    let length = (words.len() * 2) as u16;
    let name = UNICODE_STRING {
        Length: length,
        MaximumLength: length,
        Buffer: words.as_mut_ptr(),
    };
    let attrs = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.raw_handle(),
        ObjectName: &name,
        Attributes: OBJ_OPENLINK | OBJ_CASE_INSENSITIVE,
        ..Default::default()
    };
    let mut handle = ptr::null_mut();
    let mut disposition = 0;
    // SAFETY: parent is a real, open registry handle. The attributes, UTF-16
    // buffer, transaction and output pointers are valid for the call.
    unsafe {
        if create {
            nt_result(NtCreateKeyTransacted(
                &mut handle,
                KEY_READ | KEY_CREATE_SUB_KEY | KEY_SET_VALUE | view,
                &attrs,
                0,
                ptr::null(),
                0,
                tx.handle,
                &mut disposition,
            ))?;
        } else {
            nt_result(NtOpenKeyTransactedEx(
                &mut handle,
                KEY_READ | DELETE | view,
                &attrs,
                REG_OPTION_OPEN_LINK,
                tx.handle,
            ))?;
        }
    }
    // RegKey closes owned handles via RegCloseKey on every return path.
    let key = RegKey::predef(handle);
    if create && disposition != REG_CREATED_NEW_KEY {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "The original registry key already exists. Nothing was overwritten.",
        ));
    }
    reject_link(&key)?;
    Ok(key)
}

fn read_values(key: &RegKey, budget: &mut Budget) -> io::Result<BTreeMap<String, Value>> {
    let info = key.query_info()?;
    if info.sub_keys as usize > MAX_KEYS - budget.keys
        || info.values as usize > MAX_VALUES - budget.values
        || info.max_value_name_len > 16383
        || info.max_value_len as usize > MAX_BYTES - budget.bytes
    {
        return Err(invalid());
    }
    let mut values = BTreeMap::new();
    let mut name = vec![0u16; info.max_value_name_len as usize + 1];
    let mut bytes = vec![0u8; info.max_value_len as usize];
    for index in 0..info.values {
        let mut name_len = name.len() as u32;
        let mut len = bytes.len() as u32;
        let mut kind = 0;
        // SAFETY: both buffers are sized from checked metadata, and every
        // call resets the input capacities. A concurrent size change fails.
        let rc = unsafe {
            RegEnumValueW(
                key.raw_handle(),
                index,
                name.as_mut_ptr(),
                &mut name_len,
                ptr::null(),
                &mut kind,
                bytes.as_mut_ptr(),
                &mut len,
            )
        };
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
        let label = String::from_utf16(&name[..name_len as usize]).map_err(|_| invalid())?;
        let value = Value {
            kind,
            raw: bytes[..len as usize].to_vec(),
        };
        budget.add(&label, &value)?;
        if values.insert(label, value).is_some() {
            return Err(invalid());
        }
    }
    Ok(values)
}

struct Reader<'a> {
    view: u32,
    budget: Budget,
    tx: Option<&'a Transaction>,
    pending: Vec<RegKey>,
}

impl Reader<'_> {
    fn capture(&mut self, parent: &RegKey, name: &str, depth: usize) -> io::Result<Tree> {
        self.budget.enter(depth, name)?;
        let key = if let Some(tx) = self.tx {
            transacted(parent, name, tx, self.view, false)?
        } else {
            let key = parent.open_subkey_with_options_flags(
                name,
                REG_OPTION_OPEN_LINK,
                KEY_READ | self.view,
            )?;
            reject_link(&key)?;
            key
        };
        let values = read_values(&key, &mut self.budget)?;
        let mut children = BTreeMap::new();
        for child in key.enum_keys() {
            let child = child?;
            let tree = self.capture(&key, &child, depth + 1)?;
            if children.insert(child, tree).is_some() {
                return Err(invalid());
            }
        }
        let info = key.query_info()?;
        if info.values as usize != values.len() || info.sub_keys as usize != children.len() {
            return Err(invalid());
        }
        if self.tx.is_some() {
            self.pending.push(key);
        }
        Ok(Tree { values, children })
    }
}

pub(super) fn read(scope: Scope, name: &str) -> io::Result<Tree> {
    read_at(&software(scope, 0)?, scope.view(), name)
}

pub(super) fn read_at(parent: &RegKey, view: u32, name: &str) -> io::Result<Tree> {
    let mut reader = Reader {
        view,
        budget: Budget::default(),
        tx: None,
        pending: vec![],
    };
    reader.capture(parent, name, 0)
}

pub(super) fn remove(scope: Scope, name: &str, expected: &Tree) -> io::Result<()> {
    remove_at(&software(scope, 0)?, scope.view(), name, expected)
}

pub(super) fn remove_at(parent: &RegKey, view: u32, name: &str, expected: &Tree) -> io::Result<()> {
    expected.check(0, name, &mut Budget::default())?;
    let tx = Transaction::new()?;
    let mut reader = Reader {
        view,
        budget: Budget::default(),
        tx: Some(&tx),
        pending: vec![],
    };
    if &reader.capture(parent, name, 0)? != expected {
        return Err(io::Error::other(
            "The registry key changed. Run a new scan.",
        ));
    }
    for key in reader.pending {
        // SAFETY: the handle was opened in this transaction with DELETE.
        // Children are removed and their handles closed before their parents.
        nt_result(unsafe { NtDeleteKey(key.raw_handle()) })?;
    }
    tx.commit()
}

fn recreate(
    parent: &RegKey,
    name: &str,
    tree: &Tree,
    tx: &Transaction,
    view: u32,
) -> io::Result<()> {
    let key = transacted(parent, name, tx, view, true)?;
    for (label, value) in &tree.values {
        let wide: Vec<_> = label.encode_utf16().chain([0]).collect();
        // SAFETY: the label is terminated and the byte length was bounded
        // before starting the transaction, including for the default value.
        let rc = unsafe {
            RegSetValueExW(
                key.raw_handle(),
                wide.as_ptr(),
                0,
                value.kind,
                value.raw.as_ptr(),
                value.raw.len() as u32,
            )
        };
        if rc != 0 {
            return Err(io::Error::from_raw_os_error(rc as i32));
        }
    }
    if read_values(&key, &mut Budget::default())? != tree.values {
        return Err(invalid());
    }
    for (label, child) in &tree.children {
        recreate(&key, label, child, tx, view)?;
    }
    Ok(())
}

pub(super) fn check_destination(scope: Scope, name: &str) -> io::Result<()> {
    let parent = software(scope, KEY_CREATE_SUB_KEY)?;
    match parent.open_subkey_with_options_flags(name, REG_OPTION_OPEN_LINK, scope.view() | KEY_READ)
    {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "The registry key already exists. Nothing was overwritten.",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub(super) fn restore(scope: Scope, name: &str, tree: &Tree) -> io::Result<()> {
    restore_at(
        &software(scope, KEY_CREATE_SUB_KEY)?,
        scope.view(),
        name,
        tree,
    )
}

pub(super) fn restore_at(parent: &RegKey, view: u32, name: &str, tree: &Tree) -> io::Result<()> {
    tree.check(0, name, &mut Budget::default())?;
    let tx = Transaction::new()?;
    recreate(parent, name, tree, &tx, view)?;
    tx.commit()?;
    // Re-open the entire tree outside the transaction. This includes raw
    // value types, empty subkeys and the default value. Never retry a write
    // when another process changed the key immediately after commit.
    verify_committed(parent, view, name, tree)
}

fn verify_committed(parent: &RegKey, view: u32, name: &str, tree: &Tree) -> io::Result<()> {
    if read_at(parent, view, name)
        .as_ref()
        .is_ok_and(|actual| actual == tree)
    {
        Ok(())
    } else {
        Err(io::Error::other(
            "Windows committed the restore, but the key could not be verified. The backup is still available. Inspect the key before retrying.",
        ))
    }
}

/// Walk fixed HKCU registration components individually, never through links.
pub(super) fn registration_child(
    parent: &RegKey,
    name: &str,
    create_child: bool,
) -> io::Result<RegKey> {
    if !component(name) {
        return Err(invalid());
    }
    let key = parent.open_subkey_with_options_flags(
        name,
        REG_OPTION_OPEN_LINK,
        KEY_READ | Scope::User.view() | if create_child { KEY_CREATE_SUB_KEY } else { 0 },
    )?;
    reject_link(&key)?;
    Ok(key)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use winreg::{RegValue, enums};

    pub(in crate::registry) struct Fixture(pub(in crate::registry) String);

    impl Fixture {
        pub(in crate::registry) fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let name = format!(
                "UnlatchFixtureTree-{}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            );
            let (key, disposition) = software(Scope::User, KEY_CREATE_SUB_KEY)
                .unwrap()
                .create_subkey(&name)
                .unwrap();
            assert_eq!(disposition, enums::REG_CREATED_NEW_KEY);
            let fixture = Fixture(name);
            key.set_value("", &"Hello").unwrap();
            key.set_value("Count", &25u32).unwrap();
            key.set_raw_value(
                "Blob",
                &RegValue {
                    bytes: vec![0, 128, 255, 0],
                    vtype: enums::REG_BINARY,
                },
            )
            .unwrap();
            let (child, _) = key.create_subkey("Prøfile").unwrap();
            child.set_value("Wide", &u64::MAX).unwrap();
            child.create_subkey("Empty").unwrap();
            fixture
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            // Only clean the unique fixture. Avoid recursive cleanup after a
            // failed assertion, so an unexpected child is never destroyed.
            if let Ok(parent) = software(Scope::User, KEY_CREATE_SUB_KEY) {
                if let Ok(key) = parent.open_subkey(&self.0) {
                    let _ = key.delete_subkey(r"Prøfile\Empty");
                    let _ = key.delete_subkey("Prøfile");
                }
                let _ = parent.delete_subkey(&self.0);
            }
        }
    }

    #[test]
    fn post_commit_verification_includes_children_and_never_rewrites_changes() {
        let fixture = Fixture::new();
        let parent = software(Scope::User, 0).unwrap();
        let view = Scope::User.view();
        let snapshot = read_at(&parent, view, &fixture.0).unwrap();
        verify_committed(&parent, view, &fixture.0, &snapshot).unwrap();
        let child = parent
            .open_subkey_with_flags(
                format!(r"{}\Prøfile", fixture.0),
                KEY_READ | KEY_SET_VALUE | view,
            )
            .unwrap();
        child.set_value("Wide", &0u64).unwrap();
        assert!(verify_committed(&parent, view, &fixture.0, &snapshot).is_err());
        assert_eq!(child.get_value::<u64, _>("Wide").unwrap(), 0);
    }

    #[test]
    fn transaction_round_trip_preserves_raw_data_and_empty_keys() {
        let fixture = Fixture::new();
        let name = &fixture.0;
        let scope = Scope::User;
        let snapshot = read(scope, name).unwrap();
        assert!(snapshot.valid());
        assert_eq!(snapshot.counts(), (3, 4));
        assert_eq!(snapshot.values["Blob"].raw, [0, 128, 255, 0]);
        assert_eq!(snapshot.values["Count"].kind, enums::REG_DWORD as u32);
        assert!(snapshot.values.contains_key(""));
        remove(scope, name, &snapshot).unwrap();
        assert_eq!(
            read(scope, name).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        restore(scope, name, &snapshot).unwrap();
        assert_eq!(read(scope, name).unwrap(), snapshot);
        remove(scope, name, &snapshot).unwrap();
    }

    #[test]
    fn stale_snapshots_and_restore_collisions_leave_existing_data_alone() {
        let fixture = Fixture::new();
        let name = &fixture.0;
        let scope = Scope::User;
        let old = read(scope, name).unwrap();
        software(scope, 0)
            .unwrap()
            .open_subkey_with_flags(name, KEY_SET_VALUE)
            .unwrap()
            .set_value("Count", &42u32)
            .unwrap();
        let changed = read(scope, name).unwrap();
        assert_ne!(old, changed);
        assert!(remove(scope, name, &old).is_err());
        assert!(restore(scope, name, &old).is_err());
        assert_eq!(read(scope, name).unwrap(), changed);
        remove(scope, name, &changed).unwrap();
    }

    #[test]
    fn failed_restore_rolls_back_partial_writes() {
        let fixture = Fixture::new();
        let name = &fixture.0;
        let scope = Scope::User;
        let mut snapshot = read(scope, name).unwrap();
        remove(scope, name, &snapshot).unwrap();
        // Registry names are case-insensitive. The second child collides
        // after the first child and all root values have been inserted.
        snapshot
            .children
            .insert("prøfile".into(), snapshot.children["Prøfile"].clone());
        assert!(restore(scope, name, &snapshot).is_err());
        assert_eq!(
            read(scope, name).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn rejects_invalid_names_types_links_and_excessive_data() {
        let mut tree = Tree {
            values: BTreeMap::new(),
            children: BTreeMap::new(),
        };
        for name in ["", "..", r"A\B", "A/B", "A\0B"] {
            assert!(tree.check(0, name, &mut Budget::default()).is_err());
        }
        for (name, kind) in [
            ("Link", REG_LINK),
            ("SymbolicLinkValue", 3),
            ("Unknown", 123),
        ] {
            tree.values.insert(name.into(), Value { kind, raw: vec![] });
            assert!(!tree.valid());
            tree.values.clear();
        }
        tree.values.insert(
            "Huge".into(),
            Value {
                kind: 3,
                raw: vec![0; MAX_BYTES + 1],
            },
        );
        assert!(!tree.valid());
    }
}
