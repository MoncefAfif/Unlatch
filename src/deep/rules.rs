//! Embedded, declarative discovery hints. Rules never authorize an operation.
use crate::cleanup;
use serde::Deserialize;
use std::{collections::BTreeSet, sync::OnceLock};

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
    all().iter().find(|rule| rule.matches(input))
}

pub(super) fn by_folder(input: &str) -> Option<&'static Rule> {
    all()
        .iter()
        .find(|rule| rule.folders.iter().any(|s| s.eq_ignore_ascii_case(input)))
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

fn parse(data: &str) -> Option<Vec<Rule>> {
    let rules = serde_json::from_str::<Vec<Rule>>(data).ok()?;
    if rules.is_empty() || rules.len() > 1024 {
        return None;
    }
    let mut names = BTreeSet::new();
    let mut folders = BTreeSet::new();
    for rule in &rules {
        if rule.aliases.len() > 16
            || rule.folders.is_empty()
            || rule.folders.len() > 16
            || std::iter::once(&rule.name)
                .chain(&rule.aliases)
                .any(|n| !component(n) || !names.insert(cleanup::app_folder(n).to_lowercase()))
            || rule
                .folders
                .iter()
                .any(|f| !component(f) || !folders.insert(f.to_lowercase()))
        {
            return None;
        }
    }
    Some(rules)
}

pub(super) fn all() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| parse(include_str!("../../rules/apps.json")).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_rules_identify_known_aliases_without_substrings() {
        assert!(all().len() >= 20);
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
    fn fail_closed_on_commands_paths_and_ambiguous_names() {
        for data in [
            r#"[{"name":"Test","folders":["Safe"],"aliases":[],"run":"malicious"}]"#,
            r#"[{"name":"Test","folders":["..\\Safe"],"aliases":[]}]"#,
            r#"[{"name":"Test","folders":["Safe"],"aliases":["TEST"]}]"#,
            r#"[{"name":"Test","folders":["Safe","safe"],"aliases":[]}]"#,
            r#"[{"name":"Test","folders":["C:\\Users"],"aliases":[]}]"#,
            r#"[{"name":"Test","folders":["*"],"aliases":[]}]"#,
            r#"[{"name":"Test","folders":["Microsoft"],"aliases":[]}]"#,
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
