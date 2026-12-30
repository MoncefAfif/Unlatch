//! Use local package records and avoid executing an arbitrary PATH command.
//! Some WinGet installers only write normal Windows uninstall registrations
//! and have no package metadata to attribute.
use super::{Program, Row, Scan, base, paths};
use std::{collections::HashSet, path::Path};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Manager {
    WinGet,
    Chocolatey,
    Scoop,
}

impl Manager {
    fn name(self) -> &'static str {
        match self {
            Self::WinGet => "WinGet",
            Self::Chocolatey => "Chocolatey",
            Self::Scoop => "Scoop",
        }
    }

    fn query(self, id: &str) -> Option<String> {
        // Package metadata is untrusted. Never interpolate a switch, shell
        // metacharacter, whitespace or escape into a clipboard command.
        if !(1..=128).contains(&id.len())
            || !id.as_bytes()[0].is_ascii_alphanumeric()
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
            || id.contains("..")
        {
            return None;
        }
        Some(match self {
            Self::WinGet => format!("winget list --id {id} --exact"),
            Self::Chocolatey => format!("choco list --exact {id}"),
            Self::Scoop => format!("scoop info {id}"),
        })
    }
}

fn winget_id(folder: &str) -> Option<&str> {
    let pos = folder
        .to_ascii_lowercase()
        .rfind("_microsoft.winget.source_")?;
    let id = folder.get(..pos)?;
    Manager::WinGet.query(id).map(|_| id)
}

fn scoop_package(scan: &mut Scan, path: &Path) -> bool {
    // Skip the "current" junction. Inspect real version folders only.
    for version in scan.entries(path) {
        if scan.done() {
            break;
        }
        if !version.dir || version.name.eq_ignore_ascii_case("current") {
            continue;
        }
        let dir = path.join(&version.name);
        if scan
            .optional(paths::pin(&dir.join("install.json")))
            .is_some()
            && scan
                .optional(paths::pin(&dir.join("manifest.json")))
                .is_some()
        {
            return true;
        }
    }
    false
}

fn push(scan: &mut Scan, manager: Manager, id: &str, detail: String, app_id: Option<String>) {
    if let Some(query) = manager.query(id) {
        scan.push(Row {
            title: id.to_owned(),
            source: manager.name().into(),
            detail,
            app_id,
            copy: Some(("Copy lookup", query)),
            ..Default::default()
        });
    } else {
        scan.report.skipped += 1;
    }
}

fn match_location(folder: &Path, apps: &[Program]) -> Option<String> {
    let lower = folder.to_string_lossy().to_lowercase();
    let mut matching = apps.iter().filter(|app| {
        let location = app.location.to_lowercase();
        !app.hidden && Path::new(&location).starts_with(&lower)
    });
    let found = matching.next()?;
    matching.next().is_none().then(|| found.id.clone())
}

fn package_dirs(
    scan: &mut Scan,
    manager: Manager,
    root: &Path,
    apps: &[Program],
    winget: &HashSet<String>,
) {
    for entry in scan.entries(root) {
        if scan.done() {
            return;
        }
        if !entry.dir || manager.query(&entry.name).is_none() && manager != Manager::WinGet {
            continue;
        }
        let folder = root.join(&entry.name);
        let id = match manager {
            Manager::WinGet => {
                let Some(id) = winget_id(&entry.name) else {
                    continue;
                };
                if winget.contains(&id.to_ascii_lowercase()) {
                    continue;
                }
                id
            }
            Manager::Chocolatey => {
                if scan
                    .optional(paths::pin(&folder.join(format!("{}.nuspec", entry.name))))
                    .is_none()
                {
                    continue;
                }
                &entry.name
            }
            Manager::Scoop => {
                if !scoop_package(scan, &folder) {
                    continue;
                }
                &entry.name
            }
        };
        push(
            scan,
            manager,
            id,
            folder.display().to_string(),
            match_location(&folder, apps),
        );
    }
}

pub(super) fn read(scan: &mut Scan, apps: &[Program]) {
    let mut winget = HashSet::new();
    for app in apps {
        if !scan.next() {
            return;
        }
        let Some((hive, key)) = app.id.split_once('\\') else {
            continue;
        };
        let hive = match hive {
            "HKCU" => HKEY_CURRENT_USER,
            "HKLM" => HKEY_LOCAL_MACHINE,
            _ => continue,
        };
        // inventory::Program::id already carries the physical WOW6432Node.
        let Some(key) = scan
            .optional(RegKey::predef(hive).open_subkey_with_flags(key, KEY_READ | KEY_WOW64_64KEY))
        else {
            continue;
        };
        if let Some(id) = scan.optional(key.get_value::<String, _>("WinGetPackageIdentifier")) {
            push(
                scan,
                Manager::WinGet,
                &id,
                app.name.clone(),
                Some(app.id.clone()),
            );
            winget.insert(id.to_ascii_lowercase());
        }
    }
    let defaults = [
        (
            Manager::WinGet,
            base("LOCALAPPDATA").map(|p| p.join(r"Microsoft\WinGet\Packages")),
        ),
        (
            Manager::WinGet,
            base("ProgramFiles").map(|p| p.join(r"WinGet\Packages")),
        ),
        (
            Manager::WinGet,
            base("ProgramFiles(x86)").map(|p| p.join(r"WinGet\Packages")),
        ),
        (
            Manager::Chocolatey,
            base("ChocolateyInstall")
                .or_else(|| base("ProgramData").map(|p| p.join("chocolatey")))
                .map(|p| p.join("lib")),
        ),
        (
            Manager::Scoop,
            base("SCOOP")
                .or_else(|| base("USERPROFILE").map(|p| p.join("scoop")))
                .map(|p| p.join("apps")),
        ),
        (
            Manager::Scoop,
            base("SCOOP_GLOBAL")
                .or_else(|| base("ProgramData").map(|p| p.join("scoop")))
                .map(|p| p.join("apps")),
        ),
    ];
    let mut seen = HashSet::new();
    for (manager, path) in defaults {
        if let Some(root) = path
            && seen.insert(root.clone())
        {
            package_dirs(scan, manager, &root, apps, &winget);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disposable_local_package_records_cover_each_manager() {
        let mut sample = crate::discovery::tests::Sample::new();
        sample.add(
            r"win\Vendor.App_Microsoft.Winget.Source_test\readme.txt",
            b"",
        );
        sample.add(r"lib\sample\sample.nuspec", b"<package/>");
        sample.add(r"lib\other\readme.txt", b"");
        sample.add(r"apps\notes\1.0\install.json", b"{}");
        sample.add(r"apps\notes\1.0\manifest.json", b"{}");
        sample.add(r"apps\old\current\install.json", b"{}");
        sample.add(r"apps\old\current\manifest.json", b"{}");
        let mut scan = Scan::default();
        for (manager, path) in [
            (Manager::WinGet, "win"),
            (Manager::Chocolatey, "lib"),
            (Manager::Scoop, "apps"),
        ] {
            package_dirs(
                &mut scan,
                manager,
                &sample.root.join(path),
                &[],
                &HashSet::new(),
            );
        }
        let names: Vec<_> = scan.report.rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(names, ["Vendor.App", "sample", "notes"]);
        package_dirs(
            &mut scan,
            Manager::WinGet,
            &sample.root.join("win"),
            &[],
            &HashSet::from(["vendor.app".into()]),
        );
        assert_eq!(scan.report.rows.len(), 3);
    }

    #[test]
    fn untrusted_package_ids_never_become_shell_syntax_or_flags() {
        for manager in [Manager::WinGet, Manager::Chocolatey, Manager::Scoop] {
            for name in [
                "",
                "-h",
                "--other",
                "demo & echo",
                r"../test",
                r"app\dir",
                "a..b",
                "a\x60x",
                "a;b",
                "a%",
                "a$",
                "id\n",
            ] {
                assert_eq!(manager.query(name), None);
            }
            assert!(manager.query("Vendor.Example-2_x64").is_some());
        }
        assert_eq!(
            Manager::WinGet.query("Demo.App").unwrap(),
            "winget list --id Demo.App --exact"
        );
        assert_eq!(
            Manager::Chocolatey.query("app").unwrap(),
            "choco list --exact app"
        );
        assert_eq!(Manager::Scoop.query("app").unwrap(), "scoop info app");
    }

    #[test]
    fn winget_folder_mapping_retains_underscores() {
        assert_eq!(
            winget_id("Company.An_App_Microsoft.Winget.Source_8wekyb3d8bbwe"),
            Some("Company.An_App")
        );
        assert_eq!(winget_id("NotAPackage"), None);
        assert_eq!(winget_id("evil&calc_Microsoft.Winget.Source_abc"), None);
    }

    #[test]
    fn only_unambiguous_paths_link_back_to_installed_apps() {
        let app = Program {
            id: "example".into(),
            location: r"C:\Packages\Demo\Current".into(),
            ..Default::default()
        };
        let folder = Path::new(r"c:\packages\demo");
        assert_eq!(
            match_location(folder, std::slice::from_ref(&app)),
            Some("example".into())
        );
        assert!(
            match_location(Path::new(r"C:\Packages\Dem"), std::slice::from_ref(&app)).is_none()
        );
        assert!(match_location(folder, &[app.clone(), app]).is_none());
    }
}
