//! Only probe exact app leaves. A publisher or product family is a search
//! boundary, never an item. No values are read and no write handles are opened.
use super::{
    Access, Plan, Program, Progress, Row, Stats, app_folder, browser, folded, publisher, rules,
    same_name,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::atomic::Ordering::Relaxed,
};
use winreg::{RegKey, enums::*};

const MAX_BRANCHES: usize = 512;
const MAX_RESULTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Direct,
    Publisher,
    Family,
    UnknownPublisher,
}

fn safe_component(name: &str) -> bool {
    rules::component(name) && crate::registry::eligible(name)
}

fn publisher_names(input: &str) -> Vec<&str> {
    // A terminal period is legal in a registry key (e.g. "Labs, Inc.").
    // Permit it only as part of an exact recognized business suffix.
    let plain = input.strip_suffix('.').unwrap_or(input);
    if !safe_component(plain) {
        return vec![];
    }
    // Exact corporate suffixes only. Never split arbitrary words in a brand.
    if let Some((stem, suffix)) = plain.rsplit_once(' ')
        && matches!(
            suffix.to_ascii_lowercase().as_str(),
            "inc" | "llc" | "ltd" | "limited" | "gmbh" | "corp" | "corporation"
        )
        && let stem = stem.trim_end_matches(',')
        && safe_component(stem)
    {
        return vec![input, stem];
    }
    if input == plain { vec![input] } else { vec![] }
}

fn candidates(
    app: &Program,
    names: &[String],
    apps: &[Program],
    mut branches: impl FnMut(&str) -> Result<Vec<String>, String>,
) -> Result<BTreeMap<String, (String, Scope)>, String> {
    let mut candidates = BTreeMap::new();
    let mut add = |key: String, scope| {
        candidates.entry(folded(&key)).or_insert((key, scope));
    };
    let exact = app_folder(&app.name);
    let names: Vec<_> = names.iter().filter(|n| safe_component(n)).collect();
    for n in &names {
        // A dedicated leaf may sit below a publisher shared by several apps.
        // The publisher itself must not surface as a direct app key.
        if !publisher(n, &app.publisher) && !apps.iter().any(|p| publisher(n, &p.publisher)) {
            add(format!(r"Software\{n}"), Scope::Direct);
        }
    }
    if let Some((publisher, folder)) = browser(exact) {
        add(format!(r"Software\{publisher}\{folder}"), Scope::Publisher);
    }
    if names.is_empty() {
        return Ok(candidates);
    }
    for vendor in publisher_names(&app.publisher) {
        let parent = format!(r"Software\{vendor}");
        for n in &names {
            if !n.eq_ignore_ascii_case(vendor) {
                add(format!(r"{parent}\{n}"), Scope::Publisher);
            }
        }
        // One product family only. Do not recurse into app settings or
        // search an unrelated product for short aliases from the catalog.
        if safe_component(exact) {
            for branch in branches(&parent)? {
                if (safe_component(&branch) || branch.eq_ignore_ascii_case("Apps"))
                    && !names.iter().any(|n| n.eq_ignore_ascii_case(&branch))
                    && !apps.iter().any(|p| same_name(&branch, &p.name))
                {
                    add(format!(r"{parent}\{branch}\{exact}"), Scope::Family);
                }
            }
        }
    }
    if app.publisher.is_empty() && safe_component(exact) && browser(exact).is_none() {
        // With only a former display name, permit one unknown parent, no
        // aliases or substring matching. This evidence has lower confidence.
        for parent in branches("Software")? {
            if safe_component(&parent)
                && !parent.eq_ignore_ascii_case(exact)
                && !apps.iter().any(|p| same_name(&parent, &p.name))
            {
                add(
                    format!(r"Software\{parent}\{exact}"),
                    Scope::UnknownPublisher,
                );
            }
        }
    }
    Ok(candidates)
}

fn row(app: &Program, apps: &[Program], label: &str, key: &str, scope: Scope) -> Row {
    let leaf = key.rsplit('\\').next().unwrap_or_default();
    let owners: BTreeSet<_> = apps
        .iter()
        .filter(|p| {
            (app.id.is_empty() || !p.id.eq_ignore_ascii_case(&app.id))
                && (same_name(&p.name, leaf) || publisher(leaf, &p.publisher))
        })
        .map(|p| p.name.clone())
        .collect();
    let (reason, confidence) = match scope {
        Scope::Direct => ("Exact Software key name", "Possible"),
        Scope::Publisher => ("Nested publisher and app key", "Likely"),
        Scope::Family => ("Exact app key in a publisher subfolder", "Likely"),
        Scope::UnknownPublisher => ("Exact app key under an unverified publisher", "Possible"),
    };
    Row {
        path: format!(r"{label}\{key}").into(),
        reason,
        confidence,
        owners: owners.into_iter().collect(),
        stats: Stats::default(),
        access: Access::View,
        subcache: false,
    }
}

pub(super) fn scan(
    plan: &mut Plan,
    names: &[String],
    apps: &[Program],
    progress: &Progress,
) -> Result<(), String> {
    let mut matches = 0;
    for (hive, label, view) in [
        (HKEY_CURRENT_USER, "HKCU", KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, "HKLM · 64", KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, "HKLM · 32", KEY_WOW64_32KEY),
    ] {
        let open = |key: &str| {
            RegKey::predef(hive).open_subkey_with_flags(key, KEY_ENUMERATE_SUB_KEYS | view)
        };
        let keys = candidates(&plan.app, names, apps, |parent| {
            progress.check()?;
            progress.places.fetch_add(1, Relaxed);
            let mut list = Vec::new();
            match open(parent) {
                Ok(key) => {
                    for (count, entry) in key.enum_keys().enumerate() {
                        progress.check()?;
                        if count >= MAX_BRANCHES {
                            plan.skipped += 1;
                            break;
                        }
                        progress.entries.fetch_add(1, Relaxed);
                        match entry {
                            Ok(name) => list.push(name),
                            Err(_) => {
                                plan.skipped += 1;
                                break;
                            }
                        }
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(_) => plan.skipped += 1,
            }
            Ok(list)
        })?;
        for (key, scope) in keys.into_values() {
            progress.check()?;
            progress.places.fetch_add(1, Relaxed);
            match open(&key) {
                Ok(_) if matches >= MAX_RESULTS => {
                    plan.skipped += 1;
                    return Ok(());
                }
                Ok(_) => {
                    let item = row(&plan.app, apps, label, &key, scope);
                    plan.dependencies.extend(item.owners.iter().cloned());
                    plan.rows.push(item);
                    matches += 1;
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(_) => plan.skipped += 1,
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_probe_preserves_shared_vendor_and_never_offers_cleanup() {
        let app = Program {
            name: "Aster Paint (x64)".into(),
            publisher: "Aurora Labs, Inc.".into(),
            ..Default::default()
        };
        let sibling = Program {
            name: "Aster Print".into(),
            publisher: app.publisher.clone(),
            hidden: true,
            ..Default::default()
        };
        let apps = [sibling];
        let keys = candidates(
            &app,
            &["Aster Paint".into(), "Aurora Labs".into()],
            &apps,
            |_| {
                Ok(vec![
                    "Suite".into(),
                    "Aster Print".into(),
                    "Aster Paint".into(),
                    "..".into(),
                    r"bad\path".into(),
                    "Classes".into(),
                ])
            },
        )
        .unwrap();
        let wanted = r"Software\Aurora Labs\Suite\Aster Paint";
        assert_eq!(keys[&folded(wanted)].1, Scope::Family);
        assert!(keys.contains_key(&folded(r"Software\Aurora Labs, Inc.\Aster Paint")));
        assert!(!keys.contains_key(&folded(r"Software\Aurora Labs")));
        assert!(keys.values().all(|(key, _)| !key.contains("Aster Print")
            && !key.contains("bad")
            && !key.contains("Classes")
            && !key.contains("..")));
        let item = row(&app, &apps, "HKCU", wanted, Scope::Family);
        assert_eq!(item.access, Access::View);
        assert!(!super::super::eligible(&item, false));
    }

    #[test]
    fn name_only_uses_full_leaf_and_skips_system_roots_and_aliases() {
        let app = Program {
            name: "Aster Paint".into(),
            ..Default::default()
        };
        let keys = candidates(&app, &[app.name.clone(), "Aster".into()], &[], |parent| {
            assert_eq!(parent, "Software");
            Ok(vec![
                "Microsoft".into(),
                "Aster Inc".into(),
                "Aster Paint".into(),
                "Wow6432Node".into(),
            ])
        })
        .unwrap();
        let nested: Vec<_> = keys
            .values()
            .filter(|(_, s)| *s == Scope::UnknownPublisher)
            .collect();
        assert_eq!(nested.len(), 1);
        assert_eq!(nested[0].0, r"Software\Aster Inc\Aster Paint");
        let hidden = Program {
            name: app.name.clone(),
            hidden: true,
            ..Default::default()
        };
        let found = row(
            &app,
            &[hidden],
            "HKCU",
            &nested[0].0,
            Scope::UnknownPublisher,
        );
        assert_eq!(found.owners, ["Aster Paint"]);
        assert!(publisher_names("Microsoft Corporation").is_empty());
        assert!(publisher_names(r"Bad\Maker LLC").is_empty());
    }
}
