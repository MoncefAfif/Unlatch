//! Inspect installed extension manifests only. Avoid cookies, login databases,
//! browser history, executable extension code, and private browser preferences.
use super::{Row, Scan, base, paths, safe_text};
use serde_json::Value;
use std::{
    io::{self, Read},
    path::Path,
};

const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_TOTAL: u64 = 32 * 1024 * 1024;

fn read_json(path: &Path, remaining: &mut u64) -> io::Result<Value> {
    let (_guard, file) = paths::pin(path)?;
    let limit = MAX_FILE.min(*remaining);
    let mut bytes = vec![];
    file.take(limit + 1).read_to_end(&mut bytes)?;
    *remaining = remaining.saturating_sub(bytes.len() as u64);
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("Manifest exceeds the inspection limit."));
    }
    serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
        .map_err(io::Error::other)
}

fn label(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| s.len() <= 512 && safe_text(s))
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

fn locale_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 35 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn extension_name(manifest: &Value, folder: &Path, remaining: &mut u64) -> Option<String> {
    let name = label(&manifest["name"])?;
    let Some(key) = name
        .strip_prefix("__MSG_")
        .and_then(|s| s.strip_suffix("__"))
    else {
        return Some(name.to_owned());
    };
    let language = label(&manifest["default_locale"])
        .filter(|s| locale_name(s))
        .unwrap_or("en");
    for locale in ["en", language] {
        let file = folder.join("_locales").join(locale).join("messages.json");
        if let Ok(data) = read_json(&file, remaining)
            && let Some((_, record)) = data
                .as_object()?
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
            && let Some(text) = label(&record["message"])
        {
            return Some(text.to_owned());
        }
    }
    None
}

fn version_key(value: &str) -> Option<[u32; 5]> {
    let mut key = [0u32; 5];
    let (version, build) = value.split_once('_').unwrap_or((value, "0"));
    key[4] = build.parse().ok()?;
    for (k, part) in version.split('.').enumerate() {
        if k >= 4 {
            return None;
        }
        key[k] = part.parse().ok()?;
    }
    Some(key)
}

fn permissions(data: &Value) -> String {
    let mut capabilities = Vec::<&str>::new();
    for key in ["permissions", "host_permissions", "origins"] {
        if let Some(items) = data[key].as_array() {
            for value in items.iter().filter_map(Value::as_str) {
                let value = match value {
                    "<all_urls>" | "*://*/*" | "https://*/*" | "http://*/*" => "broad site access",
                    "tabs" | "history" | "downloads" | "cookies" | "clipboardRead"
                    | "clipboardWrite" | "nativeMessaging" | "proxy" | "webRequest"
                    | "bookmarks" | "management" | "debugger" => value,
                    _ => continue,
                };
                if !capabilities.contains(&value) {
                    capabilities.push(value);
                }
            }
        }
    }
    if capabilities.is_empty() {
        String::new()
    } else {
        format!("\nAccess declared  ·  {}", capabilities.join(", "))
    }
}

fn chromium(scan: &mut Scan, root: &Path, browser: &str, url: &str, remaining: &mut u64) {
    for profile in scan.entries(root) {
        if !profile.dir || !(profile.name == "Default" || profile.name.starts_with("Profile ")) {
            continue;
        }
        let extensions = root.join(&profile.name).join("Extensions");
        for entry in scan.entries(&extensions) {
            if scan.done() {
                return;
            }
            if !entry.dir || !valid_id(&entry.name) {
                continue;
            }
            let id = entry.name;
            let dir = extensions.join(&id);
            let Some((_, version)) = scan
                .entries(&dir)
                .into_iter()
                .filter(|v| v.dir)
                .filter_map(|v| version_key(&v.name).map(|key| (key, v.name)))
                .max()
            else {
                continue;
            };
            let folder = dir.join(&version);
            let Some(manifest) = scan.optional(read_json(&folder.join("manifest.json"), remaining))
            else {
                continue;
            };
            if manifest.get("theme").is_some() || manifest.get("app").is_some() {
                continue;
            }
            let title = extension_name(&manifest, &folder, remaining).unwrap_or_else(|| id.clone());
            let version = label(&manifest["version"]).unwrap_or(&version);
            scan.push(Row {
                title,
                source: format!("{browser}  ·  {}  ·  {version}", profile.name),
                detail: format!("{id}{}", permissions(&manifest)),
                copy: Some(("Copy manager address", format!("{url}?id={id}"))),
                ..Default::default()
            });
        }
    }
}

fn firefox_rows(scan: &mut Scan, profile: &str, manifest: &Value) {
    let Some(addons) = manifest["addons"].as_array() else {
        scan.report.skipped += 1;
        return;
    };
    for addon in addons {
        if !scan.next() {
            return;
        }
        if addon["type"] != "extension" || addon["location"] != "app-profile" {
            continue;
        }
        let Some(id) = label(&addon["id"]) else {
            scan.report.skipped += 1;
            continue;
        };
        let name = label(&addon["defaultLocale"]["name"]).unwrap_or(id);
        let version = label(&addon["version"]).unwrap_or("");
        let state = match addon["active"].as_bool() {
            Some(true) => "  ·  Active",
            Some(false) => "  ·  Inactive",
            None => "",
        };
        scan.push(Row {
            title: name.into(),
            source: format!("Firefox  ·  {profile}  ·  {version}{state}"),
            detail: format!("{id}{}", permissions(&addon["userPermissions"])),
            copy: Some(("Copy manager address", "about:addons".into())),
            ..Default::default()
        });
    }
}

pub(super) fn read(scan: &mut Scan) {
    let mut remaining = MAX_TOTAL;
    if let Some(local) = base("LOCALAPPDATA") {
        for (name, path, url) in [
            ("Chrome", r"Google\Chrome\User Data", "chrome://extensions/"),
            ("Edge", r"Microsoft\Edge\User Data", "edge://extensions/"),
            (
                "Brave",
                r"BraveSoftware\Brave-Browser\User Data",
                "brave://extensions/",
            ),
        ] {
            chromium(scan, &local.join(path), name, url, &mut remaining);
        }
    }
    if let Some(roaming) = base("APPDATA") {
        let root = roaming.join(r"Mozilla\Firefox\Profiles");
        for profile in scan.entries(&root).into_iter().filter(|p| p.dir) {
            if scan.done() {
                return;
            }
            let path = root.join(&profile.name).join("extensions.json");
            if let Some(manifest) = scan.optional(read_json(&path, &mut remaining)) {
                firefox_rows(scan, &profile.name, &manifest);
            }
        }
    }
    if remaining == 0 {
        scan.report.limited = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn disposable_chromium_profile_resolves_latest_localized_extension() {
        let mut sample = crate::discovery::tests::Sample::new();
        let id = "abcdefghijklmnopabcdefghijklmnop";
        let base = format!(r"Default\Extensions\{id}");
        sample.add(
            &format!(r"{base}\1.1_0\manifest.json"),
            br#"{"name":"Stale","version":"1.1"}"#,
        );
        sample.add(&format!(r"{base}\1.11_0\manifest.json"),br#"{"name":"__MSG_Test__","version":"1.11","default_locale":"fr","permissions":["downloads"]}"#);
        sample.add(
            &format!(r"{base}\1.11_0\_locales\fr\messages.json"),
            br#"{"test":{"message":"Exemple"}}"#,
        );
        sample.add(r"Profile 1\Extensions\invalid\1.0_0\manifest.json", b"{}");
        let mut scan = Scan::default();
        let mut budget = MAX_TOTAL;
        chromium(
            &mut scan,
            &sample.root,
            "Brave",
            "brave://extensions/",
            &mut budget,
        );
        assert_eq!(scan.report.rows.len(), 1);
        let row = &scan.report.rows[0];
        assert_eq!(row.title, "Exemple");
        assert!(row.source.contains("1.11"));
        assert!(row.detail.contains("downloads"));
        assert_eq!(
            row.copy.as_ref().unwrap().1,
            format!("brave://extensions/?id={id}")
        );
        assert!(budget < MAX_TOTAL);
        let mut remaining = 4;
        assert!(
            read_json(
                &sample.root.join(&base).join(r"1.11_0\manifest.json"),
                &mut remaining
            )
            .is_err()
        );
        assert_eq!(remaining, 0);
    }

    #[test]
    fn extension_paths_and_manager_links_use_only_valid_components() {
        assert!(locale_name("pt_BR"));
        assert!(!locale_name(r"..\secret"));
        assert!(!locale_name("en/../../"));
        assert!(valid_id("abcdefghijklmnopabcdefghijklmnop"));
        assert!(!valid_id("abcdefghijklmnopabcdefghijklmno?"));
        assert!(!valid_id("abcdefghijklmnopabcdefghijklmnox"));
    }

    #[test]
    fn chromium_picks_newest_version_numerically() {
        assert!(version_key("1.10.0_0") > version_key("1.9.0_1"));
        assert!(version_key("1.10.0_1") > version_key("1.10.0_0"));
        assert_eq!(version_key("1.2.3.4.5"), None);
        assert_eq!(version_key("foo"), None);
    }

    #[test]
    fn firefox_only_shows_profile_extensions_and_safe_management_uri() {
        let mut scan = Scan::default();
        firefox_rows(
            &mut scan,
            "sample",
            &json!({"addons":[
                {"type":"theme","location":"app-profile","id":"theme@example"},
                {"type":"extension","location":"app-system","id":"system@example"},
                {"type":"extension","location":"app-profile","active":false,"id":"test@example",
                 "defaultLocale":{"name":"Example"},"version":"1.2",
                 "userPermissions":{"permissions":["history","cookies"],"origins":["<all_urls>"]}}
            ]}),
        );
        assert_eq!(scan.report.rows.len(), 1);
        let item = &scan.report.rows[0];
        assert_eq!(item.title, "Example");
        assert!(item.source.contains("Inactive"));
        assert!(item.detail.contains("history, cookies, broad site access"));
        assert_eq!(item.copy.as_ref().unwrap().1, "about:addons");
    }

    #[test]
    fn extension_summary_omits_private_site_patterns() {
        let src = json!({"permissions":["history","<all_urls>","history","storage"],
            "host_permissions":["https://private.example/*","*://*/*"]});
        assert_eq!(
            permissions(&src),
            "\nAccess declared  ·  history, broad site access"
        );
    }
}
