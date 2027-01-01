//! Work performed off the event loop. Only the confirmation dialogs can
//! submit changes to installed programs, AppData or the registry.
use crate::{
    cleanup::{self, Backup, Finding},
    history,
    inventory::{self, Program},
    registry,
};

mod search;
pub(crate) use search::AppSearch;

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
    pub group: Option<String>,
    pub members: Option<std::collections::BTreeSet<String>>,
    pub apps: Vec<Program>,
    pub warnings: Vec<String>,
    pub rows: Vec<usize>,
    pub search: String,
    pub scope: Scope,
    pub sort: Sort,
    pub descending: bool,
    pub total_kb: u64,
}

impl Catalog {
    /// Show all search results from the command palette or disk chart.
    /// A scope left on the Installed apps page must not hide any matches.
    pub fn show_matches(&mut self, query: &str) {
        self.search.clear();
        self.search.push_str(query);
        self.scope = Scope::All;
        self.members = None;
        self.group = None;
        self.filter();
    }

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
        let query = AppSearch::new(&self.search);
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
                (scope
                    && self
                        .members
                        .as_ref()
                        .is_none_or(|m| crate::library::includes(m, app))
                    && query.rank(app).is_some())
                .then_some(i)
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
    pub registry: Vec<registry::Item>,
    pub warnings: Vec<String>,
    pub blocked: Option<String>,
}

/// Totals reflect only items that can pass the current review. Nested caches
/// and their parent are never candidates in the same mode.
#[derive(Default)]
pub(crate) struct FolderPlan<'a> {
    pub eligible: usize,
    pub eligible_bytes: u64,
    pub selected: Vec<&'a Finding>,
    pub selected_bytes: u64,
    pub personal: usize,
}

impl Report {
    pub(crate) fn folder_plan(
        &self,
        mode: cleanup::FolderMode,
        prefs: &crate::preferences::Prefs,
        checked: &[bool],
    ) -> FolderPlan<'_> {
        let mut plan = FolderPlan::default();
        if self.blocked.is_some() || prefs.protected(&self.app) {
            return plan;
        }
        for (i, (entry, eligible)) in self.folder_rows(mode).enumerate() {
            if !eligible || prefs.excludes_path(&entry.path) {
                continue;
            }
            plan.eligible += 1;
            plan.eligible_bytes = plan.eligible_bytes.saturating_add(entry.bytes);
            if checked.get(i) == Some(&true) {
                plan.selected.push(entry);
                plan.selected_bytes = plan.selected_bytes.saturating_add(entry.bytes);
                plan.personal += usize::from(entry.preview.personal_data());
            }
        }
        plan
    }

    /// Keep the parent visible for its paths and personal file hints. Never
    /// offer a parent and one of its children in the same move.
    pub(crate) fn folder_rows(
        &self,
        mode: cleanup::FolderMode,
    ) -> impl Iterator<Item = (&Finding, bool)> {
        let whole = mode == cleanup::FolderMode::Whole;
        self.found.iter().flat_map(move |folder| {
            std::iter::once((folder, whole)).chain(
                folder
                    .caches
                    .iter()
                    .filter(move |_| !whole)
                    .map(|cache| (cache, !cache.preview.personal_data())),
            )
        })
    }

    pub fn paused(app: Program, reason: String) -> Self {
        Self {
            app,
            found: vec![],
            registry: vec![],
            warnings: vec![],
            blocked: Some(reason),
        }
    }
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

#[derive(Default)]
pub struct Recovery {
    /// This listing requested content verification. Legacy folders without
    /// a saved checksum remain metadata-only even in a full inspection.
    pub content_checked: bool,
    pub folder_warning: bool,
    pub registry_warning: bool,
    pub folders: Vec<Backup>,
    pub registry: Vec<registry::Backup>,
    pub warnings: Vec<String>,
}

impl Recovery {
    pub(crate) fn load() -> Self {
        Self::read_backups(false)
    }

    pub(crate) fn read_backups(content_checked: bool) -> Self {
        let mut result = Self {
            content_checked,
            ..Self::default()
        };
        let listing = if content_checked {
            cleanup::verify_backups()
        } else {
            cleanup::backups_with_warnings()
        };
        match listing {
            Ok((folders, warnings)) => {
                result.folders = folders;
                result.warnings = warnings;
            }
            Err(e) => result
                .warnings
                .push(format!("Could not read quarantined folders. {e}")),
        }
        result.folder_warning = !result.warnings.is_empty();
        match registry::backups() {
            Ok((items, warnings)) => {
                result.registry = items;
                result.registry_warning = !warnings.is_empty();
                result.warnings.extend(warnings);
            }
            Err(e) => {
                result.registry_warning = true;
                result
                    .warnings
                    .push(format!("Could not read registry backups. {e}"));
            }
        }
        result
    }
}

fn scan(app: Program, apps: &[Program], blocked: Option<String>) -> Report {
    let (registry, mut warnings) = registry::scan(&app, apps);
    let mut found = match cleanup::scan_with_warnings(&app) {
        Ok((entries, notes)) => {
            warnings.extend(notes);
            entries
        }
        Err(e) => {
            warnings.push(format!("Could not check AppData. {e}"));
            vec![]
        }
    };
    found.retain(|item| {
        if in_use(&item.path, apps) {
            warnings.push(format!(
                "Skipped {}. Another installed program may use this folder.",
                item.path.display()
            ));
            false
        } else {
            true
        }
    });
    let blocked = blocked.or_else(|| still_installed(&app, apps).then(||
        "Windows still lists this app. Finish uninstalling and scan again to enable cleanup.".into()));
    Report {
        app,
        found,
        registry,
        warnings,
        blocked,
    }
}

// Refresh after every cleanup attempt, even when some moves failed. Keep the
// original registration so a publisher-specific folder is still discoverable.
fn rescan(app: Program, notice: Option<String>, mut problems: Vec<String>) -> Done {
    let ((mut apps, warnings), blocked) = match inventory::checked_list() {
        Ok(apps) => ((apps, vec![]), None),
        Err(e) => {
            let reason =
                format!("Could not verify installed apps. {e} Scan again before making changes.");
            match inventory::list_with_warnings() {
                Ok(listing) => (listing, Some(reason)),
                Err(_) => {
                    let mut report = Report::paused(app, reason);
                    report.warnings = problems;
                    return Done::Scanned(Box::new(report), None, notice);
                }
            }
        }
    };
    let mut report = scan(app, &apps, blocked);
    problems.append(&mut report.warnings);
    report.warnings = problems;
    apps.retain(inventory::visible);
    Done::Scanned(Box::new(report), Some((apps, warnings)), notice)
}

pub enum Job {
    RecoveryTool(crate::recovery_tools::Action),
    Extra(crate::extras::Action),
    Refresh,
    Scan(Program),
    Uninstall(Program),
    BatchLaunch(Program, bool),
    Move(Program, Vec<Finding>, cleanup::FolderMode),
    Restore(Backup),
    Purge(Backup),
    RemoveKey(Program, registry::Item),
    RestoreKey(registry::Backup),
    Recovery,
    History,
    ClearHistory(Option<Vec<history::Event>>),
}

type Listing = (Vec<Program>, Vec<String>);

pub enum Done {
    /// No vendor process started. Only this outcome undoes a restart checkpoint.
    LaunchRejected(String),
    RecoveryTool(crate::recovery_tools::Outcome),
    Extra(Box<crate::extras::Outcome>),
    List(Listing),
    Scanned(Box<Report>, Option<Listing>, Option<String>),
    Changed(String),
    Backups(Recovery),
    History(Vec<history::Event>, Option<String>),
}

// A logging failure must never turn a completed move or removal into a
// retryable operation. Report it separately from the actual outcome.
fn log_action(
    app: &str,
    action: &str,
    detail: &str,
    result: &Result<(), String>,
) -> Option<String> {
    let summary = match result {
        Ok(()) => detail.to_owned(),
        Err(err) => format!("{detail} — {err}"),
    };
    history::record(app, action, &summary, result.is_ok())
        .err()
        .map(|e| format!("Could not save history. {e}"))
}

fn recovered(
    app: &str,
    action: &str,
    detail: String,
    result: Result<(), String>,
    mut message: String,
) -> Result<Done, String> {
    let warning = log_action(app, action, &detail, &result);
    if let Some(w) = warning {
        message.push_str(&format!(" {w}"));
    }
    result.map(|()| Done::Changed(message))
}

impl Job {
    pub fn writing(&self) -> bool {
        if let Self::RecoveryTool(action) = self {
            return action.writing();
        }
        if let Self::Extra(action) = self {
            return action.writing();
        }
        matches!(
            self,
            Self::Move(..)
                | Self::RemoveKey(..)
                | Self::Restore(_)
                | Self::Purge(_)
                | Self::RestoreKey(_)
                | Self::ClearHistory(_)
        )
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::RecoveryTool(action) => action.label(),
            Self::Extra(action) => action.label(),
            Self::Refresh => "Reading installed apps…",
            Self::Scan(_) => "Checking AppData and the registry…",
            Self::Uninstall(_) | Self::BatchLaunch(..) => {
                "Finish the uninstaller in its own window. Unlatch will then check for leftovers."
            }
            Self::Move(..) => "Moving selected folders to recovery…",
            Self::Restore(_) => "Restoring the original folder…",
            Self::Purge(_) => "Permanently deleting the selected quarantine copy…",
            Self::RemoveKey(..) => "Verifying the backup before registry cleanup…",
            Self::RestoreKey(_) => "Restoring the registry backup…",
            Self::Recovery => "Reading folders and registry backups…",
            Self::History => "Reading local cleanup history…",
            Self::ClearHistory(_) => "Clearing local cleanup history…",
        }
    }

    pub fn run(self, stop: &std::sync::atomic::AtomicBool) -> Result<Done, String> {
        let quiet = matches!(self, Self::BatchLaunch(_, true));
        match self {
            Self::Refresh => inventory::list_with_warnings().map(Done::List),
            Self::Recovery => Ok(Done::Backups(Recovery::load())),
            Self::RecoveryTool(action) => Ok(Done::RecoveryTool(action.run())),
            Self::Extra(action) => action.run().map(|result| Done::Extra(Box::new(result))),
            Self::History => history::load().map(|events| Done::History(events, None)),
            Self::ClearHistory(reviewed) => {
                history::clear(reviewed.as_deref())?;
                Ok(Done::History(
                    vec![],
                    Some("Cleanup history cleared. Recovery files were kept.".into()),
                ))
            }
            Self::Scan(app) => Ok(rescan(app, None, vec![])),
            Self::Uninstall(app) | Self::BatchLaunch(app, _) => {
                let launched = inventory::launch(&app, quiet);
                if launched.is_ok() && !cfg!(test) {
                    let _ = history::record(
                        &app.name,
                        "Start vendor uninstaller",
                        "Only the launch was confirmed. Check that the app was removed.",
                        true,
                    );
                }
                let process = match launched {
                    Err(reason) => return Ok(Done::LaunchRejected(reason)),
                    Ok(None) => return Err(
                        "Uninstaller opened. Windows cannot track it. Refresh when it finishes."
                            .into(),
                    ),
                    Ok(Some(handle)) => handle,
                };
                let status = inventory::wait_for_exit(&process, stop)?;
                Ok(after_uninstall(app, status))
            }
            Self::Move(app, findings, mode) => {
                let mut errors = vec![];
                let mut moved = 0;
                for finding in findings {
                    // Each move has its own check. The inventory can change
                    // while the preceding folder is being verified.
                    let result = inventory::checked_list().and_then(|current| {
                        let owner_path = match mode {
                            cleanup::FolderMode::KeepData => {
                                finding.path.parent().ok_or("Missing app folder.")?
                            }
                            cleanup::FolderMode::Whole => &finding.path,
                        };
                        if still_installed(&app, &current) || in_use(owner_path, &current) {
                            return Err(
                                "This folder may belong to an installed app. It was kept.".into()
                            );
                        }
                        cleanup::move_leftover(&app, &finding, mode).map(|_| ())
                    });
                    let detail = format!(
                        "{} · {}",
                        finding.path.display(),
                        human_bytes(finding.bytes)
                    );
                    if let Some(warning) =
                        log_action(&app.name, "Move to recovery", &detail, &result)
                    {
                        errors.push(warning);
                    }
                    match result {
                        Ok(()) => moved += 1,
                        Err(e) => errors.push(format!("{} — {e}", finding.path.display())),
                    }
                }
                let summary = (moved > 0).then(|| format!("Moved {moved} folder(s) to Recovery."));
                Ok(rescan(app, summary, errors))
            }
            Self::Restore(backup) => recovered(
                &backup.app,
                "Restore folder",
                backup.original.display().to_string(),
                cleanup::restore(&backup),
                "Folder restored to its original location.".into(),
            ),
            Self::Purge(backup) => {
                let result = crate::recovery_tools::purge(&backup);
                let space = match &result {
                    Ok(Some(bytes)) => format!("Observed free-space change {bytes:+} bytes"),
                    _ => "Free-space change unavailable".into(),
                };
                recovered(
                    &backup.app,
                    "Delete permanently",
                    format!(
                        "{} · {} · {}",
                        backup.original.display(),
                        human_bytes(backup.bytes),
                        space
                    ),
                    result.map(|_| ()),
                    format!(
                        "Permanently deleted {} of quarantined files. {space}.",
                        human_bytes(backup.bytes)
                    ),
                )
            }
            Self::RemoveKey(app, item) => {
                let result = inventory::checked_list().and_then(|current| {
                    if still_installed(&app, &current) {
                        return Err(
                            "Windows still lists this application. The key was kept.".into()
                        );
                    }
                    registry::remove(&app, &current, &item)
                });
                let mut errors: Vec<_> =
                    log_action(&app.name, "Back up and remove key", &item.path(), &result)
                        .into_iter()
                        .collect();
                let notice = match result {
                    Ok(()) => {
                        Some("Registry key removed. Its verified backup is in Recovery.".into())
                    }
                    Err(e) => {
                        errors.push(e);
                        None
                    }
                };
                Ok(rescan(app, notice, errors))
            }
            Self::RestoreKey(backup) => recovered(
                backup.item.name(),
                "Restore key",
                backup.item.path(),
                registry::restore(&backup),
                "Registry key restored. Its backup was retained.".into(),
            ),
        }
    }
}

fn after_uninstall(app: Program, status: inventory::LaunchStatus) -> Done {
    let reason = match status {
        inventory::LaunchStatus::Finished => {
            return rescan(
                app,
                Some("Uninstaller closed. Check that the program was removed.".into()),
                vec![],
            );
        }
        inventory::LaunchStatus::Stopped => {
            "Stopped waiting. The vendor uninstaller may still be running. Finish it, then select Scan again."
        }
        inventory::LaunchStatus::Restart => {
            "The uninstaller requested a restart. Restart Windows, then choose Resume scan in Installed apps."
        }
    };
    Done::Scanned(Box::new(Report::paused(app, reason.into())), None, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_totals_count_only_movable_selections_without_double_counting_caches() {
        use crate::cleanup::FolderMode::{KeepData, Whole};
        let mut parent = crate::cleanup::sample_finding();
        let parent_bytes = parent.bytes;
        let mut cache = parent.clone();
        cache.path.push("Cache");
        cache.preview = Default::default();
        cache.bytes = 42;
        let mut personal = parent.clone();
        personal.path.push("Data");
        parent.caches = vec![cache, personal];
        let mut r = Report {
            app: Program::default(),
            found: vec![parent],
            registry: vec![],
            warnings: vec![],
            blocked: None,
        };
        let mut prefs = crate::preferences::Prefs::default();
        let all = [true; 3];
        let p = r.folder_plan(KeepData, &prefs, &all);
        assert_eq!(
            (p.eligible, p.eligible_bytes, p.selected_bytes, p.personal),
            (1, 42, 42, 0)
        );
        assert_eq!(r.folder_plan(KeepData, &prefs, &[true]).selected_bytes, 0);
        let p = r.folder_plan(Whole, &prefs, &all);
        assert_eq!(
            (p.eligible, p.eligible_bytes, p.selected_bytes, p.personal),
            (1, parent_bytes, parent_bytes, 1)
        );
        r.blocked = Some("Review only".into());
        assert!(r.folder_plan(Whole, &prefs, &all).selected.is_empty());
        r.blocked = None;
        prefs
            .protect_path(r.found[0].caches[0].path.to_str().unwrap())
            .unwrap();
        for mode in [KeepData, Whole] {
            let p = r.folder_plan(mode, &prefs, &all);
            assert_eq!((p.eligible, p.selected_bytes), (0, 0));
        }
    }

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
    fn interrupted_or_restart_required_uninstalls_pause_cleanup() {
        for status in [
            inventory::LaunchStatus::Stopped,
            inventory::LaunchStatus::Restart,
        ] {
            let target = program("Example", 0, true);
            let Done::Scanned(report, None, None) = after_uninstall(target.clone(), status) else {
                panic!("Expected a paused scan");
            };
            assert_eq!(report.app, target);
            assert!(report.blocked.is_some());
            assert!(report.found.is_empty() && report.registry.is_empty());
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
