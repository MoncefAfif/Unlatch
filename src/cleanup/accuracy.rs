//! Ordinary AppData precision and restore check on a disposable profile.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

// Independent ground truth: (registration display name, actual folder).
// Using app_folder() or candidates() would repeat scanner errors in the oracle.
const APPS: [(&str, &str); 12] = [
    ("Aster Sketch", "Aster Sketch"),
    ("Beryl Mixer (x64)", "Beryl Mixer"),
    ("Cedar Edit (x86)", "Cedar Edit"),
    ("Delta Room (64-bit)", "Delta Room"),
    ("Ember Note (32-bit)", "Ember Note"),
    ("Fjord 12", "Fjord 12"),
    ("Grove.View", "Grove.View"),
    ("Horizon-TV", "Horizon-TV"),
    ("Índigo Studio", "Índigo Studio"),
    ("Jade & Ink", "Jade & Ink"),
    ("Kite_Draw", "Kite_Draw"),
    ("Lumen 2.1", "Lumen 2.1"),
];

struct Profile(PathBuf);

impl Drop for Profile {
    fn drop(&mut self) {
        // Only the new, exclusively created temporary directory.
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn synthetic_folder_precision_and_restore() {
    // The test-only folder override is thread-local and dies with this worker.
    std::thread::spawn(run).join().unwrap();
}

fn run() {
    let root = std::env::temp_dir().join(format!(
        "ul-accuracy-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let profile = Profile(root);
    set_test_profile(profile.0.clone());
    let roots = Roots::current().unwrap();
    assert_eq!(roots.local, profile.0.join("Local"));
    assert_eq!(roots.roaming, profile.0.join("Roaming"));

    let mut apps = vec![];
    let mut targets = BTreeMap::new();
    let mut decoys = BTreeMap::new();
    // Seed all apps before the first scan. Each has a direct folder and
    // a publisher-nested folder on opposite sides of the profile.
    for (index, (name, folder)) in APPS.into_iter().enumerate() {
        let publisher = if index % 2 == 0 {
            "Slate Labs"
        } else {
            "Quartz Works"
        };
        apps.push(Program {
            name: name.into(),
            publisher: publisher.into(),
            ..Default::default()
        });
        let (direct, nested) = if index % 2 == 0 {
            (&roots.local, &roots.roaming)
        } else {
            (&roots.roaming, &roots.local)
        };
        for path in [direct.join(folder), nested.join(publisher).join(folder)] {
            fs::create_dir_all(path.join("settings")).unwrap();
            let seed = targets.len() as u8;
            let data = [
                ("state.bin", vec![seed; 32]),
                ("settings/user.dat", vec![!seed; 96]),
            ];
            for (file, bytes) in &data {
                fs::write(path.join(file), bytes).unwrap();
            }
            assert!(targets.insert(path, (index, data)).is_none());
        }
        for path in [
            direct.join(format!("{folder} Plus")),
            nested.join(format!("Backup {folder}")),
            nested.join("Unrelated Publisher").join(folder),
            nested.join(publisher).join(format!("{folder}-old")),
        ] {
            fs::create_dir_all(&path).unwrap();
            let marker = [decoys.len() as u8];
            fs::write(path.join("keep.bin"), marker).unwrap();
            assert!(decoys.insert(path, marker).is_none());
        }
    }
    assert!(decoys.keys().all(|path| !targets.contains_key(path)));

    let mut seen = BTreeSet::new();
    let mut matches = vec![];
    let mut unexpected = vec![];
    for (index, app) in apps.iter().enumerate() {
        let (found, warnings) = scan_with_warnings(app).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        for finding in found {
            assert!(
                seen.insert((index, finding.path.clone())),
                "duplicate finding"
            );
            if targets
                .get(&finding.path)
                .is_some_and(|(owner, _)| *owner == index)
            {
                matches.push((app, finding));
            } else {
                unexpected.push((index, finding.path));
            }
        }
    }

    // Only quarantine confirmed true positives, even if discovery regresses.
    for (app, finding) in &matches {
        let backup = quarantine(app, finding).unwrap();
        assert_eq!(backup.original, finding.path);
        assert!(!finding.path.try_exists().unwrap());
    }
    let intact_decoys = || {
        decoys
            .iter()
            .filter(|(path, marker)| {
                fs::read(path.join("keep.bin")).is_ok_and(|bytes| bytes == **marker)
            })
            .count()
    };
    assert_eq!(
        intact_decoys(),
        decoys.len(),
        "decoy changed during quarantine"
    );
    let (verified, warnings) = verify_backups().unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(verified.len(), matches.len());
    let mut files = 0;
    let mut bytes = 0;
    for backup in &verified {
        let (_, data) = &targets[&backup.original];
        assert!(backup.has_checksum());
        restore(backup).unwrap();
        for (name, expected) in data {
            let actual = fs::read(backup.original.join(name)).unwrap();
            assert_eq!(&actual, expected);
            files += 1;
            bytes += actual.len();
        }
    }
    let (remaining, warnings) = backups_with_warnings().unwrap();
    assert!(remaining.is_empty() && warnings.is_empty());
    let tp = matches.len();
    let fp = unexpected.len();
    let missed = targets.len() - tp;
    let precision = 100.0 * tp as f64 / seen.len().max(1) as f64;
    let recall = 100.0 * tp as f64 / targets.len() as f64;
    let untouched = intact_decoys();
    println!(
        "UNLATCH_ACCURACY,apps={},targets={},decoys={},true_positives={tp},false_positives={fp},false_negatives={missed},precision_pct={precision:.2},recall_pct={recall:.2},restored_folders={},verified_files={files},restored_bytes={bytes},untouched_decoys={untouched}",
        apps.len(),
        targets.len(),
        decoys.len(),
        verified.len()
    );
    assert!(unexpected.is_empty(), "false positives: {unexpected:?}");
    assert_eq!(missed, 0);
    assert_eq!(untouched, decoys.len());
}
