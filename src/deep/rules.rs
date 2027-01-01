//! Embedded, declarative discovery hints. Rules never authorize an operation.
use crate::cleanup;
use serde::Deserialize;
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Rule {
    pub name: String,
    aliases: Vec<String>,
    pub folders: Vec<String>,
}

impl Rule {
    pub fn matches(&self, input: &str) -> bool {
        let name = cleanup::app_folder(input);
        self.name.eq_ignore_ascii_case(name)
            || self.aliases.iter().any(|s| s.eq_ignore_ascii_case(name))
    }
}

pub(super) fn by_app(input: &str) -> Option<&'static Rule> {
    let catalog = catalog();
    let key = cleanup::app_folder(input).to_ascii_lowercase();
    catalog.names.get(&key).map(|&index| &catalog.rules[index])
}

pub(super) fn by_folder(input: &str) -> Option<&'static Rule> {
    let catalog = catalog();
    catalog
        .folders
        .get(&input.to_ascii_lowercase())
        .map(|&index| &catalog.rules[index])
}

pub(super) fn component(name: &str) -> bool {
    cleanup::dedicated(name)
        && cleanup::dedicated(&name.to_uppercase().to_lowercase())
        && !name.starts_with(['.', '{'])
        && !name.chars().any(|c|matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
        && !matches!(name.to_ascii_lowercase().as_str(),
            "windowsapps" | "windows nt" | "microsoft shared" | "program files (x86)"
            | "mozilla.org" | "saved games" | "default" | "application" | "local settings"
            | "public" | "drivers" | "binaries" | "images" | "favorites" | "cookies"
            | "plugins" | "extensions" | "recent" | "backups" | "webcache" | "webview2"
            | "microsoft corporation" | "google llc" | "bravesoftware"
            | "service worker" | "internet explorer" | "software" | "classes" | "policies"
            | "serviceprofiles" | "wow6432node" | "windows defender" | "uninstall" | "uninstaller"
            | "music" | "pictures" | "videos" | "accounts" | "startmenu" | "users"
            | "registry" | "config.msi" | "installer" | "windows kits")
}

// Orphan discovery compares a candidate with every installed registration.
// Build both exact-match indexes only when a scan first needs the catalog.
#[derive(Default)]
struct Catalog {
    rules: Vec<Rule>,
    names: BTreeMap<String, usize>,
    folders: BTreeMap<String, usize>,
}

#[cfg(test)]
fn parse(data: &str) -> Option<Catalog> {
    parse_many(&[data])
}

fn parse_many(sources: &[&str]) -> Option<Catalog> {
    let mut rules = Vec::new();
    for data in sources {
        rules.extend(serde_json::from_str::<Vec<Rule>>(data).ok()?);
    }
    if rules.is_empty() || rules.len() > 1024 {
        return None;
    }
    let mut names = BTreeMap::new();
    let mut folders = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for (index, rule) in rules.iter().enumerate() {
        if rule.aliases.len() > 16 || rule.folders.is_empty() || rule.folders.len() > 16 {
            return None;
        }
        let labels = std::iter::once(&rule.name).chain(&rule.aliases);
        for (key, is_folder) in labels
            .map(|s| (s, false))
            .chain(rule.folders.iter().map(|s| (s, true)))
        {
            // The scanner resolves display names and folder names in either
            // direction. A shared spelling must identify the very same app.
            // Reject ambiguous Unicode case variants without widening matches.
            if !component(key)
                || cleanup::app_folder(key) != key
                || owners
                    .insert(key.to_uppercase().to_lowercase(), index)
                    .is_some_and(|owner| owner != index)
            {
                return None;
            }
            let map = if is_folder { &mut folders } else { &mut names };
            if map.insert(key.to_ascii_lowercase(), index).is_some() {
                return None;
            }
        }
    }
    Some(Catalog {
        rules,
        names,
        folders,
    })
}

fn catalog() -> &'static Catalog {
    static RULES: OnceLock<Catalog> = OnceLock::new();
    RULES.get_or_init(|| {
        parse_many(&[
            include_str!("../../rules/apps.json"),
            include_str!("../../rules/windows.json"),
        ])
        .unwrap_or_default()
    })
}

pub(super) fn all() -> &'static [Rule] {
    &catalog().rules
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_rules_identify_known_aliases_without_substrings() {
        assert!(all().len() >= 591);
        assert_eq!(by_folder("FalloutShelter").unwrap().name, "Fallout Shelter");
        assert!(by_folder("FalloutShelter-old").is_none());
        let name = "Microsoft Visual Studio Code (User)";
        assert_eq!(by_folder("Code").unwrap().name, by_app(name).unwrap().name);
        assert_eq!(
            by_app("GitHub Desktop (x64)").unwrap().name,
            "GitHub Desktop"
        );
        assert!(by_app("Discord Pro").is_none());
        assert!(by_folder("DiscordBackup").is_none());
    }

    #[test]
    fn every_mapping_resolves_only_its_own_display_and_directory_names() {
        for rule in all() {
            for label in std::iter::once(&rule.name).chain(&rule.aliases) {
                for suffix in ["", " (x64)", " (x86)", " (64-bit)", " (32-bit)"] {
                    let input = format!("{}{suffix}", label.to_ascii_uppercase());
                    assert!(rule.matches(&input), "{input}");
                    assert!(std::ptr::eq(by_app(&input).unwrap(), rule), "{input}");
                }
                for near in [format!("{label} Backup"), format!("Old {label}")] {
                    assert!(by_app(&near).is_none(), "{near}");
                    assert!(!rule.matches(&near));
                }
            }
            for name in &rule.folders {
                let found = by_folder(&name.to_ascii_uppercase()).unwrap();
                assert!(std::ptr::eq(found, rule), "{name}");
                assert!(by_folder(&format!("{name}-old")).is_none(), "{name}");
                assert!(by_folder(&format!("Copy of {name}")).is_none(), "{name}");
            }
        }
    }

    #[test]
    fn orphan_discovery_on_disposable_exact_and_neighboring_directories() {
        use crate::deep::{Progress, files};
        use std::{collections::BTreeSet, fs, time::SystemTime};

        let root = std::env::temp_dir().join(format!(
            "unlatch-rules-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let mut expected = BTreeSet::new();
        let mut created = Vec::new();
        for name in all().iter().flat_map(|rule| &rule.folders) {
            expected.insert((name.clone(), true));
            for dir in [root.join(name), root.join(format!("{name}-old"))] {
                fs::create_dir(&dir).unwrap();
                created.push(dir);
            }
        }
        // A known cache can be discovered without a rule, but it must never
        // cause system, shared or user-profile roots to appear as candidates.
        for name in [
            "Windows",
            "Microsoft",
            "OneDrive",
            "Documents",
            "Fixture Tool",
        ] {
            let dir = root.join(name);
            fs::create_dir(&dir).unwrap();
            fs::create_dir(dir.join("Cache")).unwrap();
            created.push(dir.clone());
            created.push(dir.join("Cache"));
        }
        expected.insert(("Fixture Tool".into(), false));
        let found = files::discover(&root, &Progress::default());
        for dir in created.into_iter().rev() {
            fs::remove_dir(dir).unwrap();
        }
        fs::remove_dir(root).unwrap();
        assert_eq!(
            found.unwrap().into_iter().collect::<BTreeSet<_>>(),
            expected
        );
    }

    #[test]
    fn fail_closed_on_commands_paths_and_ambiguous_names() {
        for data in [
            r#"[{"name":"Test","folders":["Safe"],"aliases":[],"run":"malicious"}]"#,
            r#"[{"name":"Test","folders":["..\\Safe"],"aliases":[]}]"#,
            r#"[{"name":"Test","folders":["Safe"],"aliases":["TEST"]}]"#,
            r#"[{"name":"Test","folders":["Safe","safe"],"aliases":[]}]"#,
            r#"[{"name":"Test","folders":["C:\\Users"],"aliases":[]}]"#,
            r#"[{"name":"Test","folders":["*"],"aliases":[]}]"#,
            r#"[{"name":"Test","folders":["Microsoft"],"aliases":[]}]"#,
            r#"[{"name":"Windows (x64)","folders":["Fixture"],"aliases":[]}]"#,
            r#"[{"name":"Alpha","folders":["Beta"],"aliases":[]},{"name":"BETA","folders":["Other"],"aliases":[]}]"#,
            r#"[{"name":"Alpha","folders":["Alpha"],"aliases":["Beta"]},{"name":"Gamma","folders":["beta"],"aliases":[]}]"#,
            r#"[{"name":"Alpha","folders":["Alpha"],"aliases":[]},{"name":"Beta","folders":["Gamma"],"aliases":["ALPHA"]}]"#,
            r#"[{"name":"Alpha","folders":["Omega"],"aliases":[]},{"name":"Beta","folders":["omega"],"aliases":[]}]"#,
            r#"[{"name":"Alpha","folders":["Straße"],"aliases":[]},{"name":"Beta","folders":["STRASSE"],"aliases":[]}]"#,
        ] {
            assert!(parse(data).is_none(), "{data}");
        }
        for invalid in [
            ".hidden",
            "Unlatch",
            " App",
            "LPT1.txt",
            "s\u{202e}ystem",
            "App..",
            "Users",
            "settings",
            "SAFE~1",
        ] {
            assert!(!component(invalid), "{invalid}");
        }
    }
}
