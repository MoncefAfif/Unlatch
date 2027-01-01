//! Ordinary AppData precision and restore check on a disposable profile.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

// Independent ground truth: (registration display name, actual folder).
// Using app_folder() or candidates() would repeat scanner errors in the oracle.
const APPS: [(&str, &str); 30] = [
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
    ("Mallow Box", "Mallow Box"),
    ("Nacre Video", "Nacre Video"),
    ("Ocean Tuner", "Ocean Tuner"),
    ("Plume.Recorder", "Plume.Recorder"),
    ("Quartz Desk (x64)", "Quartz Desk"),
    ("River.Media", "River.Media"),
    ("Summer-Frame", "Summer-Frame"),
    ("Tulip Office", "Tulip Office"),
    ("Umber Arts", "Umber Arts"),
    ("Violet Notes (x86)", "Violet Notes"),
    ("Willow Chart", "Willow Chart"),
    ("Xenon Reader", "Xenon Reader"),
    ("Yarrow Mail", "Yarrow Mail"),
    ("Zinnia Tunes", "Zinnia Tunes"),
    ("Quartz Desk Plus 2", "Quartz Desk Plus 2"),
    ("Étude Planner", "Étude Planner"),
    ("Arctic_Piano", "Arctic_Piano"),
    ("Nordic Tone (64-bit)", "Nordic Tone"),
];

struct Profile(PathBuf);

// Measure the volume, not the sum of manifest sizes. A concurrent write
// elsewhere on that volume can move the result in either direction.
#[test]
#[ignore = "local disk benchmark, writes 60 MiB to a disposable profile"]
fn observed_free_space() {
    std::thread::spawn(|| {
        use std::os::windows::ffi::OsStrExt;
        fn available(root: &Path) -> u64 {
            let path: Vec<_> = root.as_os_str().encode_wide().chain([0]).collect();
            let mut bytes = 0;
            // SAFETY: NUL-terminated directory and a writable count.
            assert_ne!(
                unsafe {
                    windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                        path.as_ptr(),
                        &mut bytes,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    )
                },
                0
            );
            bytes
        }
        let root = std::env::temp_dir().join(format!(
            "ul-space-{}-{}",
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
        fs::create_dir(&roots.local).unwrap();
        fs::create_dir(&roots.roaming).unwrap();
        assert!(available(&profile.0) > 200 * 1024 * 1024);
        let mut random = 0x8ca4_b053u32;
        let mut payload = vec![0; 2 * 1024 * 1024];
        let mut backups = Vec::new();
        for (name, folder) in APPS {
            for n in &mut payload {
                random ^= random << 13;
                random ^= random >> 17;
                random ^= random << 5;
                *n = random as u8;
            }
            let p = roots.local.join(folder);
            fs::create_dir(&p).unwrap();
            fs::write(p.join("payload.bin"), &payload).unwrap();
            let app = Program {
                name: name.into(),
                ..Default::default()
            };
            let (found, warnings) = scan_with_warnings(&app).unwrap();
            assert!(warnings.is_empty());
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].path, p);
            let backup = quarantine(&app, &found[0]).unwrap();
            assert_eq!(backup.bytes, payload.len() as u64);
            backups.push(backup);
        }
        let before = available(&profile.0);
        for backup in &backups {
            purge(backup).unwrap();
        }
        let after = available(&profile.0);
        assert!(backups_with_warnings().unwrap().0.is_empty());
        println!(
            "UNLATCH_SPACE,apps={},payload_bytes={},observed_change_bytes={}",
            backups.len(),
            payload.len() * backups.len(),
            i128::from(after) - i128::from(before)
        );
    })
    .join()
    .unwrap();
}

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
    let more: Vec<_> = (1..=70)
        .map(|n| {
            let folder = format!("Lark Suite {n:02}");
            let suffix = ["", " (x64)", " (x86)", " (32-bit)", " (64-bit)"][n % 5];
            (format!("{folder}{suffix}"), folder)
        })
        .collect();
    for (index, (name, folder)) in APPS
        .into_iter()
        .chain(more.iter().map(|(a, b)| (a.as_str(), b.as_str())))
        .enumerate()
    {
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

// All writes are in an isolated profile. Only the root names and their local
// or roaming locations come from real app references. Contents are synthetic.
#[test]
fn documented_layouts_keep_user_data_and_restore_only_the_selected_cache() {
    std::thread::spawn(|| {
        let root = std::env::temp_dir().join(format!("ul-layouts-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let profile = Profile(root);
        set_test_profile(profile.0.clone());
        let roots = Roots::current().unwrap();
        assert_eq!(roots.local, profile.0.join("Local"));
        assert_eq!(roots.roaming, profile.0.join("Roaming"));
        fs::create_dir(&roots.local).unwrap();
        fs::create_dir(&roots.roaming).unwrap();
        let cases: Vec<(String,bool,String,usize)> = serde_json::from_str(include_str!("../../rules/layouts.json")).unwrap();
        assert!(cases.len()>=50);
        let mut visited=BTreeSet::new();
        let mut restored=0;
        let mut moved_bytes=0;
        for (name, local, folder, line) in &cases {
            let base=if *local { &roots.local } else { &roots.roaming };
            let home=base.join(folder);
            let decoy=base.join(format!("{folder}-old"));
            let cache=home.join("Cache");
            let personal=home.join("GPUCache");
            assert!(visited.insert(home.clone()));
            for p in [&decoy,&cache,&personal] {fs::create_dir_all(p).unwrap();}
            let bytes = format!("layout-{line}");
            fs::write(cache.join("test.bin"), &bytes).unwrap();
            fs::write(personal.join("slot.sav"), b"save").unwrap();
            fs::write(home.join("profile.json"), b"settings").unwrap();
            fs::write(decoy.join("test.bin"), b"unrelated").unwrap();
            let app=Program{name:name.clone(),..Default::default()};
            let (found,warnings)=scan_with_warnings(&app).unwrap();
            assert!(warnings.is_empty(), "{name}: {warnings:?}");
            assert_eq!(found.len(),1,"{name}");
            // Compare actual directory identities. Windows preserves casing
            // even when the registration uses a different spelling.
            assert_eq!(identity(&directory(&home,false).unwrap()).unwrap(),found[0].identity);
            let candidates=&found[0].caches;
            assert_eq!(candidates.len(),2);
            let protected=candidates.iter().find(|f|f.identity==identity(&directory(&personal,false).unwrap()).unwrap()).unwrap();
            assert!(protected.preview.personal_data());
            assert!(roots.move_leftover(&app,protected,FolderMode::KeepData).is_err());
            let selected=candidates.iter().find(|f|f.identity==identity(&directory(&cache,false).unwrap()).unwrap()).unwrap();
            let backup=roots.move_leftover(&app,selected,FolderMode::KeepData).unwrap();
            assert!(!cache.exists() && backup.has_checksum());
            assert_eq!(fs::read(personal.join("slot.sav")).unwrap(),b"save");
            assert_eq!(fs::read(home.join("profile.json")).unwrap(),b"settings");
            assert_eq!(fs::read(decoy.join("test.bin")).unwrap(),b"unrelated");
            roots.restore(&backup).unwrap();
            assert_eq!(fs::read(cache.join("test.bin")).unwrap(),bytes.as_bytes());
            moved_bytes+=backup.bytes;
            restored+=1;
        }
        println!("UNLATCH_LAYOUTS,layouts={},caches_restored={restored},preserved_saves={restored},preserved_settings={restored},untouched_decoys={restored},verified_bytes={moved_bytes}",cases.len());
    }).join().unwrap();
}
