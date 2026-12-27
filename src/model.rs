//! Work performed off the event loop. Only the confirmation dialogs can
//! submit Uninstall, Move or Restore jobs.
use crate::{
    cleanup::{self, Backup, Finding},
    inventory::{self, Program},
};
use winreg::{RegKey, enums::*};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Personal,
    Machine,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Name,
    Installed,
    Size,
}

#[derive(Default)]
pub struct Catalog {
    pub apps: Vec<Program>,
    pub rows: Vec<usize>,
    pub search: String,
    pub scope: Scope,
    pub sort: Sort,
    pub descending: bool,
    pub total_kb: u64,
}

impl Catalog {
    pub fn sort_by(&mut self, column: Sort) {
        self.descending = if self.sort == column {
            !self.descending
        } else {
            column != Sort::Name
        };
        self.sort = column;
        self.filter();
    }

    pub fn filter(&mut self) {
        let query = self.search.trim().to_lowercase();
        self.rows = self
            .apps
            .iter()
            .enumerate()
            .filter_map(|(i, app)| {
                let scope = match self.scope {
                    Scope::All => true,
                    Scope::Personal => app.per_user,
                    Scope::Machine => !app.per_user,
                };
                let matches = query.is_empty()
                    || [&app.name, &app.publisher, &app.version]
                        .iter()
                        .any(|field| field.to_lowercase().contains(&query));
                (scope && matches).then_some(i)
            })
            .collect();
        self.total_kb = self
            .rows
            .iter()
            .fold(0u64, |n, &i| n.saturating_add(self.apps[i].size_kb));
        self.rows
            .sort_by_cached_key(|&i| self.apps[i].name.to_lowercase());
        let app = |i: &usize| &self.apps[*i];
        match self.sort {
            Sort::Name if self.descending => self.rows.reverse(),
            Sort::Name => (),
            Sort::Size => self
                .rows
                .sort_by(|a, b| compare(app(a).size_kb, app(b).size_kb, 0, self.descending)),
            Sort::Installed => self.rows.sort_by(|a, b| {
                compare(
                    app(a).installed.as_str(),
                    app(b).installed.as_str(),
                    "",
                    self.descending,
                )
            }),
        }
    }
}

fn compare<T: Ord>(a: T, b: T, missing: T, desc: bool) -> std::cmp::Ordering {
    (a == missing)
        .cmp(&(b == missing))
        .then_with(|| if desc { b.cmp(&a) } else { a.cmp(&b) })
}

pub fn human_bytes(bytes: u64) -> String {
    let mut n = bytes as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB", "PB", "EB"] {
        if n < 1024. {
            break;
        }
        n /= 1024.;
        unit = next;
    }
    if n < 10. && n.fract() > 0.05 {
        format!("{n:.1} {unit}")
    } else {
        format!("{n:.0} {unit}")
    }
}

pub fn reported(kb: u64) -> String {
    if kb == 0 {
        "—".into()
    } else {
        human_bytes(kb.saturating_mul(1024))
    }
}

pub struct Report {
    pub app: Program,
    pub found: Vec<Finding>,
    pub registry: Vec<String>,
    pub installed: bool,
}

fn still_installed(target: &Program, apps: &[Program]) -> bool {
    let name = cleanup::app_folder(&target.name).to_lowercase();
    apps.iter().any(|p| {
        (!target.id.is_empty() && p.id == target.id)
            || cleanup::app_folder(&p.name).to_lowercase() == name
    })
}

// Protect apps whose registered display name differs from their folder name.
// Compare components, so a directory called Music will not match MusicBox.
fn in_use(folder: &std::path::Path, apps: &[Program]) -> bool {
    let root = folder.to_string_lossy().to_lowercase();
    let root = std::path::Path::new(&root);
    apps.iter().any(|p| {
        let location = p.location.to_lowercase();
        let exe = p.command.trim_start_matches('"').to_lowercase();
        let icon = p.icon.trim_start_matches('"').to_lowercase();
        [location, exe, icon]
            .iter()
            .any(|path| std::path::Path::new(path).starts_with(root))
    })
}

// These are hints for manual inspection. There is intentionally no registry
// write operation and no recursive or fuzzy search.
fn registry_hints(name: &str) -> Vec<String> {
    let name = cleanup::app_folder(name);
    if name.is_empty() || name.len() > 200 || name.contains(['\\', '/', '\0']) {
        return vec![];
    }
    let mut result = Vec::new();
    for (hive, prefix, view, suffix) in [
        (HKEY_CURRENT_USER, "HKCU", KEY_WOW64_64KEY, ""),
        (HKEY_LOCAL_MACHINE, "HKLM", KEY_WOW64_64KEY, ""),
        (
            HKEY_LOCAL_MACHINE,
            "HKLM",
            KEY_WOW64_32KEY,
            " (32-bit view)",
        ),
    ] {
        let path = format!(r"Software\{name}");
        if RegKey::predef(hive)
            .open_subkey_with_flags(&path, KEY_READ | view)
            .is_ok()
        {
            result.push(format!(r"{prefix}\{path}{suffix}"));
        }
    }
    result
}

fn scan(app: Program, apps: &[Program]) -> Result<Report, String> {
    Ok(Report {
        installed: still_installed(&app, apps),
        found: cleanup::scan(&app)?
            .into_iter()
            .filter(|item| !in_use(&item.path, apps))
            .collect(),
        registry: registry_hints(&app.name),
        app,
    })
}

pub enum Job {
    Refresh,
    Scan(Program),
    Uninstall(Program),
    Move(Program, Vec<Finding>),
    Restore(Backup),
    Recovery,
}

pub enum Done {
    List(Vec<Program>),
    Scanned(Box<Report>, Vec<Program>, Option<String>),
    Moved(String),
    Restored,
    Backups(Vec<Backup>),
}

impl Job {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Refresh => "Reading installed apps…",
            Self::Scan(_) => "Checking AppData and the registry…",
            Self::Uninstall(_) => {
                "Finish the uninstaller in its own window. Unlatch will then check for leftovers."
            }
            Self::Move(..) => "Moving selected folders to recovery…",
            Self::Restore(_) => "Restoring the original folder…",
            Self::Recovery => "Reading recovery folders…",
        }
    }

    pub fn run(self) -> Result<Done, String> {
        match self {
            Self::Refresh => inventory::list().map(Done::List),
            Self::Recovery => cleanup::backups().map(Done::Backups),
            Self::Scan(app) => {
                let apps = inventory::list()?;
                Ok(Done::Scanned(Box::new(scan(app, &apps)?), apps, None))
            }
            Self::Uninstall(app) => {
                let status = inventory::launch(&app)?;
                let apps = inventory::list()?;
                Ok(Done::Scanned(
                    Box::new(scan(app, &apps)?),
                    apps,
                    Some(status),
                ))
            }
            Self::Move(app, findings) => {
                let current = inventory::list()?;
                if still_installed(&app, &current)
                    || findings.iter().any(|item| in_use(&item.path, &current))
                {
                    return Err(
                        "This app is still listed as installed. Scan again after uninstalling it."
                            .into(),
                    );
                }
                let mut errors = vec![];
                let mut moved = 0;
                for finding in findings {
                    match cleanup::quarantine(&app, &finding) {
                        Ok(_) => moved += 1,
                        Err(e) => errors.push(format!("{} — {e}", finding.path.display())),
                    }
                }
                let summary = format!("Moved {moved} folder(s) to recovery.");
                if !errors.is_empty() {
                    errors.insert(0, summary);
                    return Err(errors.join("\n"));
                }
                Ok(Done::Moved(summary))
            }
            Self::Restore(backup) => cleanup::restore(&backup).map(|_| Done::Restored),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(name: &str, kb: u64, personal: bool) -> Program {
        Program {
            name: name.into(),
            publisher: "Northwind".into(),
            size_kb: kb,
            per_user: personal,
            ..Default::default()
        }
    }

    #[test]
    fn missing_sizes_stay_last_in_either_direction() {
        let mut c = Catalog {
            apps: vec![
                program("Z", 0, false),
                program("A", 4, true),
                program("B", 5, false),
            ],
            ..Default::default()
        };
        c.sort_by(Sort::Size);
        assert_eq!(c.rows, [2, 1, 0]);
        c.sort_by(Sort::Size);
        assert_eq!(c.rows, [1, 2, 0]);
        c.scope = Scope::Personal;
        c.search = " WIND ".into();
        c.filter();
        assert_eq!(c.rows, [1]);
        assert_eq!(c.total_kb, 4);
    }

    #[test]
    fn folder_guards_check_installed_paths_across_different_app_names() {
        let mut app = program("Visual Tools", 0, false);
        app.command = r#""C:\Apps\Studio\remove.exe" /interactive"#.into();
        let apps = [app];
        assert!(in_use(std::path::Path::new(r"C:\apps\STUDIO"), &apps));
        assert!(!in_use(std::path::Path::new(r"C:\apps\stud"), &apps));
    }

    #[test]
    fn prevent_moves_for_known_names_or_registry_ids() {
        let mut target = program("example", 0, true);
        let mut app = program("Example (x64)", 0, false);
        assert!(still_installed(&target, &[app.clone()]));
        target.name = "Other".into();
        assert!(!still_installed(&target, &[app.clone()]));
        app.id = "a1".into();
        target.id = "a1".into();
        assert!(still_installed(&target, &[app]));
    }
}
