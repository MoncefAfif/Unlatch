//! Discovery is metadata only. Neither evidence scores nor community hints
//! authorize cleanup. Rebuild the independent move policy at review and commit.
use super::{
    Progress,
    files::{self, Area, CACHES, Stats},
    rules,
};
use crate::{
    cleanup::{self, Finding, app_folder},
    history,
    inventory::{self, Program},
    preferences::Prefs,
    registry, windows_tools,
};
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
};
use windows_sys::Win32::UI::Shell::{CSIDL_APPDATA, CSIDL_LOCAL_APPDATA};
use winreg::{RegKey, enums::*};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    Installed,
    Broken,
    Unlisted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Access {
    Cache,
    Data,
    Force,
    View,
}

#[derive(Clone)]
pub(super) struct Row {
    pub path: PathBuf,
    pub reason: &'static str,
    pub confidence: &'static str,
    pub owners: Vec<String>,
    pub stats: Stats,
    pub access: Access,
    pub subcache: bool,
}

pub(super) struct Plan {
    pub app: Program,
    pub state: State,
    pub rows: Vec<Row>,
    pub dependencies: BTreeSet<String>,
    pub total: Stats,
    pub skipped: usize,
    pub command: Option<String>,
    pub matched_rule: Option<&'static str>,
}

pub(super) struct Orphan {
    pub name: String,
    pub path: PathBuf,
    pub catalog: bool,
}

#[derive(Default)]
pub(super) struct Discovery {
    pub orphans: Vec<Orphan>,
    pub skipped: usize,
}

pub(super) struct Decision {
    pub app: Program,
    pub row: Row,
    pub keep: bool,
}

pub(super) struct Review {
    pub decision: Decision,
    pub finding: Finding,
}

fn folded(s: &str) -> String {
    s.trim().to_uppercase().to_lowercase()
}

fn same_name(left: &str, right: &str) -> bool {
    if publisher(app_folder(left), app_folder(right))
        || publisher(app_folder(right), app_folder(left))
    {
        return true;
    }
    let resolve = |input: &str| rules::by_app(input).or_else(|| rules::by_folder(input));
    matches!((resolve(left), resolve(right)), (Some(a), Some(b)) if a.name == b.name)
}

fn publisher(name: &str, input: &str) -> bool {
    folded(input)
        .strip_prefix(&folded(name))
        .is_some_and(|s| s.is_empty() || s.starts_with([' ', '.', ',']))
}

// These normalized strings are compared only. They never become I/O targets.
fn reference(raw: &str) -> String {
    let mut text = folded(raw.trim().trim_matches('"')).replace('/', "\\");
    if let Some(rest) = text.strip_prefix(r"\\?\") {
        text = rest.into();
    }
    if text.contains('%') {
        for key in [
            "LOCALAPPDATA",
            "APPDATA",
            "USERPROFILE",
            "PROGRAMFILES",
            "PROGRAMFILES(X86)",
            "PROGRAMDATA",
        ] {
            let marker = format!("%{}%", key.to_ascii_lowercase());
            if text.contains(&marker)
                && let Ok(value) = std::env::var(key)
            {
                text = text.replace(&marker, &folded(&value));
            }
        }
    }
    text
}

fn overlap(path: &Path, other: &Program) -> bool {
    let base = folded(&path.to_string_lossy());
    let base = Path::new(&base);
    let location = reference(&other.location);
    let location = Path::new(&location);
    if location.is_absolute() && (location.starts_with(base) || base.starts_with(location)) {
        return true;
    }
    // Commands and icons may be quoted and followed by arguments or an icon index.
    // Do not execute or resolve any of these paths.
    [&other.command, &other.icon].iter().any(|s| {
        let value = reference(s);
        Path::new(&value).starts_with(base)
            || value
                .split('"')
                .any(|piece| Path::new(piece).starts_with(base))
    })
}

fn owners(app: &Program, path: &Path, apps: &[Program]) -> Vec<String> {
    let mut result = BTreeSet::new();
    for other in apps {
        if !app.id.is_empty() && app.id.eq_ignore_ascii_case(&other.id) {
            continue;
        }
        if same_name(&app.name, &other.name)
            || publisher(app_folder(&app.name), &other.publisher)
            || overlap(path, other)
        {
            result.insert(other.name.clone());
        }
    }
    result.into_iter().collect()
}

fn state(app: &Program, apps: &[Program]) -> State {
    if app.id.is_empty() {
        if apps.iter().any(|p| same_name(&p.name, &app.name)) {
            State::Installed
        } else {
            State::Unlisted
        }
    } else if apps.contains(app)
        && windows_tools::missing_uninstaller(app).is_some()
        && registry::registration::scan()
            .entries
            .iter()
            .any(|c| c.program == *app)
    {
        State::Broken
    } else {
        // A stale selection never silently turns into an unlisted app.
        State::Installed
    }
}

fn direct(name: &str) -> bool {
    rules::component(name)
        && browser(name).is_none()
        && rules::by_folder(name).is_none_or(|rule| rule.matches(name))
}

fn browser(name: &str) -> Option<(&'static str, &'static str)> {
    let name = name.to_ascii_lowercase();
    Some(match name.as_str() {
        "google chrome" => ("Google", "Chrome"),
        "brave" | "brave browser" => ("BraveSoftware", "Brave-Browser"),
        "microsoft edge" => ("Microsoft", "Edge"),
        "mozilla firefox" => ("Mozilla", "Firefox"),
        _ if name.starts_with("mozilla firefox (x64 ")
            || name.starts_with("mozilla firefox (x86 ") =>
        {
            ("Mozilla", "Firefox")
        }
        _ => return None,
    })
}

// Never open a registration's raw InstallLocation. Reconstruct a descendant
// using safe literal names beneath one of the fixed, system-provided roots.
fn registered_path(roots: &[(Area, PathBuf)], location: &str) -> Option<PathBuf> {
    let path = location.trim_end_matches('\\');
    for (area, root) in roots {
        if !matches!(area, Area::Shared | Area::Data | Area::Programs) {
            continue;
        }
        let base = root.to_str()?;
        if !path
            .get(..base.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(base))
        {
            continue;
        }
        let Some(parts) = path[base.len()..].strip_prefix('\\') else {
            continue;
        };
        let parts: Vec<_> = parts.split('\\').collect();
        if parts.len() > 6 || parts.iter().any(|part| !rules::component(part)) {
            continue;
        }
        let mut target = root.clone();
        for part in parts {
            target.push(part);
        }
        return Some(target);
    }
    None
}

fn access(app: &Program, status: State, area: Area, path: &Path, sub: bool, alias: bool) -> Access {
    let name = app_folder(&app.name);
    if alias || !direct(name) || name.eq_ignore_ascii_case(&app.publisher) {
        return Access::View;
    }
    match (status, area, sub) {
        (State::Unlisted, Area::Data, true) => Access::Cache,
        (State::Unlisted, Area::Data, false) => Access::Data,
        (State::Broken, Area::Programs | Area::Data, false)
            if !app.location.is_empty()
                && normalized_location(app, path)
                && windows_tools::missing_uninstaller(app).is_some_and(|exe| {
                    Path::new(&folded(&exe)).starts_with(folded(&path.to_string_lossy()))
                }) =>
        {
            Access::Force
        }
        _ => Access::View,
    }
}

fn normalized_location(app: &Program, path: &Path) -> bool {
    Path::new(&folded(&app.location)) == Path::new(&folded(&path.to_string_lossy()))
}

pub(super) fn discover(progress: &Progress) -> Result<Discovery, String> {
    let apps = inventory::checked_list()?;
    let mut result = Discovery::default();
    for id in [CSIDL_LOCAL_APPDATA, CSIDL_APPDATA] {
        progress.check()?;
        let Ok(root) = files::known(id) else {
            result.skipped += 1;
            continue;
        };
        let Ok(found) = files::discover(&root, progress) else {
            result.skipped += 1;
            continue;
        };
        for (name, catalog) in found {
            progress.check()?;
            let path = root.join(&name);
            let app = Program {
                name: name.clone(),
                ..Default::default()
            };
            if owners(&app, &path, &apps).is_empty() {
                if result.orphans.len() >= 256 {
                    result.skipped += 1;
                    break;
                }
                result.orphans.push(Orphan {
                    name,
                    path,
                    catalog,
                });
            }
        }
    }
    result
        .orphans
        .sort_by_cached_key(|o| (!o.catalog, folded(&o.name)));
    progress.check()?;
    Ok(result)
}

#[derive(Clone, Copy)]
struct PathSpec<'a> {
    area: Area,
    name: &'a str,
    publisher: Option<&'a str>,
    alias: bool,
}

impl Plan {
    fn reference_folder(
        &mut self,
        path: PathBuf,
        apps: &[Program],
        progress: &Progress,
        reason: &'static str,
        confidence: &'static str,
    ) -> Result<(), String> {
        progress.check()?;
        let path_folded = folded(&path.to_string_lossy());
        let target = Path::new(&path_folded);
        if self.rows.iter().any(|row| {
            let candidate = folded(&row.path.to_string_lossy());
            let existing = Path::new(&candidate);
            target.starts_with(existing) || existing.starts_with(target)
        }) {
            return Ok(());
        }
        progress.places.fetch_add(1, Relaxed);
        match files::measure(&path, false, progress) {
            Ok(stats) => {
                let owners = owners(&self.app, &path, apps);
                self.dependencies.extend(owners.iter().cloned());
                self.total.add(&stats);
                self.rows.push(Row {
                    path,
                    reason,
                    confidence,
                    owners,
                    stats,
                    access: Access::View,
                    subcache: false,
                });
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(_) => self.skipped += 1,
        }
        Ok(())
    }

    fn directory(
        &mut self,
        root: &Path,
        spec: PathSpec<'_>,
        apps: &[Program],
        progress: &Progress,
    ) -> Result<(), String> {
        let mut path = root.to_owned();
        if let Some(publisher) = spec.publisher {
            path.push(publisher);
        }
        path.push(spec.name);
        if spec.area == Area::Shortcut {
            path = path.with_file_name(format!("{}.lnk", spec.name));
        }
        let candidates = std::iter::once(None)
            .chain(CACHES.iter().filter(|_| spec.area == Area::Data).map(Some));
        for cache in candidates {
            progress.check()?;
            progress.places.fetch_add(1, Relaxed);
            let dest = cache.map_or_else(|| path.clone(), |name| path.join(name));
            let stats = match if spec.area == Area::Shortcut {
                files::shortcut(&dest)
            } else {
                files::measure(&dest, cache.is_some(), progress)
            } {
                Ok(stats) => stats,
                Err(e) => {
                    if e.kind() != io::ErrorKind::NotFound {
                        self.skipped += 1;
                    }
                    if cache.is_none() {
                        break;
                    }
                    continue;
                }
            };
            let mut linked = owners(&self.app, &path, apps);
            if spec.alias {
                let alias = Program {
                    name: spec.name.into(),
                    id: self.app.id.clone(),
                    ..Default::default()
                };
                linked.extend(owners(&alias, &path, apps));
                linked.sort();
                linked.dedup();
            }
            self.dependencies.extend(linked.iter().cloned());
            let (reason, confidence) = if cache.is_some() {
                ("Recognized cache name under the app folder", "Likely")
            } else if spec.alias {
                ("Folder alias from the community database", "Possible")
            } else if spec.area == Area::Shortcut {
                ("Exact shortcut name. Target not opened.", "Possible")
            } else if normalized_location(&self.app, &path) {
                ("Exact registered installation directory", "Strong")
            } else if spec.publisher.is_some() {
                ("Both publisher and program names match", "Likely")
            } else if spec.area == Area::Shared {
                ("Exact name in a machine-wide location", "Possible")
            } else if spec.area == Area::Temp {
                ("Exact name in local temporary storage", "Possible")
            } else {
                ("Exact folder name only", "Possible")
            };
            let access = if linked.is_empty() && !stats.incomplete {
                access(
                    &self.app,
                    self.state,
                    spec.area,
                    &dest,
                    cache.is_some(),
                    spec.alias,
                )
            } else {
                Access::View
            };
            if cache.is_none() {
                self.total.add(&stats);
            }
            self.rows.push(Row {
                path: dest,
                reason,
                confidence,
                owners: linked,
                stats,
                access,
                subcache: cache.is_some(),
            });
        }
        Ok(())
    }

    fn registry(
        &mut self,
        name: &str,
        nested: Option<&str>,
        progress: &Progress,
    ) -> Result<(), String> {
        let key = nested.map_or_else(
            || format!(r"Software\{name}"),
            |publisher| format!(r"Software\{publisher}\{name}"),
        );
        for (hive, label, view) in [
            (HKEY_CURRENT_USER, "HKCU", KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, "HKLM · 64", KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, "HKLM · 32", KEY_WOW64_32KEY),
        ] {
            progress.check()?;
            progress.places.fetch_add(1, Relaxed);
            // Existence only, without querying any registry values.
            match RegKey::predef(hive).open_subkey_with_flags(&key, KEY_ENUMERATE_SUB_KEYS | view) {
                Ok(_) => self.rows.push(Row {
                    path: format!(r"{label}\{key}").into(),
                    reason: if nested.is_some() {
                        "Nested publisher and app key"
                    } else {
                        "Exact Software key name"
                    },
                    confidence: if nested.is_some() {
                        "Likely"
                    } else {
                        "Possible"
                    },
                    owners: vec![],
                    stats: Stats::default(),
                    access: Access::View,
                    subcache: false,
                }),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(_) => self.skipped += 1,
            }
        }
        Ok(())
    }
}

// Only the post-uninstall flow may interpret a former registration as absent.
// Retain its original ID for lock checks, and re-evaluate before every write.
fn scan_state(app: &Program, apps: &[Program], former: bool) -> State {
    if !former {
        return state(app, apps);
    }
    if apps.iter().any(|p| {
        (!app.id.is_empty() && app.id.eq_ignore_ascii_case(&p.id)) || same_name(&p.name, &app.name)
    }) {
        State::Installed
    } else {
        State::Unlisted
    }
}

pub(super) fn scan(app: Program, former: bool, progress: &Progress) -> Result<Plan, String> {
    let name = app_folder(&app.name).to_string();
    if !rules::component(&name) {
        return Err(
            "Choose a dedicated application name without path separators or shared system names."
                .into(),
        );
    }
    let apps = inventory::checked_list()?;
    progress.check()?;
    let status = scan_state(&app, &apps, former);
    let command = (!app.id.is_empty())
        .then(|| inventory::preview(&app).ok())
        .flatten();
    let rule = rules::by_app(&app.name).or_else(|| rules::by_folder(&name));
    let publisher = rules::component(&app.publisher).then(|| app.publisher.clone());
    let mut plan = Plan {
        app,
        state: status,
        rows: vec![],
        dependencies: BTreeSet::new(),
        total: Stats::default(),
        skipped: 0,
        command,
        matched_rule: rule.map(|v| v.name.as_str()),
    };
    if Path::new(&plan.app.location).is_absolute() {
        plan.dependencies
            .extend(owners(&plan.app, Path::new(&plan.app.location), &apps));
    }
    let roots = files::roots(&mut plan.skipped);
    let mut names = vec![name.clone()];
    if let Some(rule) = rule {
        names.extend(
            rule.folders
                .iter()
                .filter(|n| !name.eq_ignore_ascii_case(n))
                .cloned(),
        );
    }
    for n in &names {
        for (area, root) in &roots {
            let spec = PathSpec {
                area: *area,
                name: n,
                publisher: None,
                alias: n != &name,
            };
            plan.directory(root, spec, &apps, progress)?;
            if let Some(publisher) = publisher.as_deref()
                && matches!(area, Area::Data | Area::Shared | Area::Shortcut)
            {
                plan.directory(
                    root,
                    PathSpec {
                        publisher: Some(publisher),
                        ..spec
                    },
                    &apps,
                    progress,
                )?;
            }
        }
        plan.registry(n, None, progress)?;
        if let Some(publisher) = publisher.as_deref() {
            plan.registry(n, Some(publisher), progress)?;
        }
    }
    if let Some((publisher, folder)) = browser(&name) {
        for (area, root) in &roots {
            if *area == Area::Data {
                plan.reference_folder(
                    root.join(publisher).join(folder),
                    &apps,
                    progress,
                    "Conventional browser profile location",
                    "Likely",
                )?;
            }
        }
        plan.registry(folder, Some(publisher), progress)?;
    }
    if apps.contains(&plan.app)
        && let Some(path) = registered_path(&roots, &plan.app.location)
    {
        plan.reference_folder(
            path,
            &apps,
            progress,
            "Exact registered installation directory",
            "Strong",
        )?;
    }
    progress.check()?;
    Ok(plan)
}

pub(super) fn eligible(row: &Row, keep: bool) -> bool {
    if row.stats.incomplete || !row.owners.is_empty() {
        return false;
    }
    match row.access {
        Access::View => false,
        Access::Cache => !keep || row.stats.hints == 0,
        Access::Data | Access::Force => !keep,
    }
}

fn approved_scope(app: &Program, path: &Path, sub: bool) -> Result<(Area, PathBuf), String> {
    let name = app_folder(&app.name);
    if !direct(name) {
        return Err("This folder name is protected.".into());
    }
    let local = files::known(CSIDL_LOCAL_APPDATA).map_err(|e| e.to_string())?;
    let roaming = files::known(CSIDL_APPDATA).map_err(|e| e.to_string())?;
    let mut bases = vec![(Area::Programs, local.join("Programs").join(name))];
    for root in [local, roaming] {
        bases.push((Area::Data, root.join(name)));
        if rules::component(&app.publisher) {
            bases.push((Area::Data, root.join(&app.publisher).join(name)));
        }
    }
    bases
        .into_iter()
        .find(|(area, base)| {
            if sub {
                *area == Area::Data
                    && CACHES
                        .iter()
                        .any(|cache| base.join(cache).as_os_str() == path.as_os_str())
            } else {
                path.as_os_str() == base.as_os_str()
            }
        })
        .ok_or_else(|| "This path is outside the per-user cleanup scope.".to_string())
}

fn current() -> Result<(Prefs, Vec<Program>), String> {
    if cfg!(any(test, feature = "preview")) {
        return Err("Sample mode cannot move files.".into());
    }
    Ok((Prefs::local()?, inventory::checked_list()?))
}

fn validate(
    request: &Decision,
    current: Result<(Prefs, Vec<Program>), String>,
) -> Result<(), String> {
    let (prefs, apps) = current?;
    let Decision { app, row, keep } = request;
    if prefs.protected(app) || prefs.excludes_path(&row.path) || !eligible(row, *keep) {
        return Err("This item is protected or is limited to preview.".into());
    }
    let (area, base) = approved_scope(app, &row.path, row.subcache)?;
    let status = scan_state(
        app,
        &apps,
        !app.id.is_empty() && matches!(row.access, Access::Cache | Access::Data),
    );
    if access(app, status, area, &row.path, row.subcache, false) != row.access
        || !owners(app, &base, &apps).is_empty()
    {
        return Err("The registration, location or ownership changed. Scan again.".into());
    }
    Ok(())
}

pub(super) fn review(decision: Decision, progress: &Progress) -> Result<Review, String> {
    review_with(decision, progress, current())
}

fn review_with(
    decision: Decision,
    progress: &Progress,
    current: Result<(Prefs, Vec<Program>), String>,
) -> Result<Review, String> {
    validate(&decision, current)?;
    progress.check()?;
    let finding = cleanup::review_folder(&decision.app, &decision.row.path)?;
    // Evaluate privacy after fingerprinting. Quarantine verifies the same
    // fingerprint again immediately before moving the reviewed directory.
    let stats = files::measure(&finding.path, decision.row.subcache, progress)
        .map_err(|e| e.to_string())?;
    progress.check()?;
    if stats.incomplete || stats.bytes != finding.bytes || decision.row.stats.bytes != finding.bytes
    {
        return Err("Folder contents changed or could not be verified. Scan again.".into());
    }
    if decision.keep && (finding.preview.personal_data() || stats.hints > 0) {
        return Err(
            "Keep my data found possible personal files. This cache was left untouched.".into(),
        );
    }
    Ok(Review { decision, finding })
}

pub(super) fn commit(review: Review) -> Result<String, String> {
    commit_with(review, current())
}

fn commit_with(
    review: Review,
    current: Result<(Prefs, Vec<Program>), String>,
) -> Result<String, String> {
    let Review { decision, finding } = review;
    if finding.path != decision.row.path || (decision.keep && finding.preview.personal_data()) {
        return Err("Review this folder again before moving it.".into());
    }
    validate(&decision, current)?;
    let result = cleanup::quarantine(&decision.app, &finding);
    let log = history::record(
        &decision.app.name,
        "Deep scan quarantine",
        &format!(
            "{} · {}",
            finding.path.display(),
            crate::model::human_bytes(finding.bytes)
        ),
        result.is_ok(),
    );
    result?;
    let mut message =
        String::from("Moved one folder to Recovery. Permanent deletion is a separate step.");
    if decision.row.access == Access::Force {
        message.push_str(" Review its listing under Windows tools → Broken entries.");
    }
    if log.is_err() {
        message.push_str(" History could not be saved.");
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> Program {
        Program {
            name: name.to_owned(),
            ..Default::default()
        }
    }

    #[test]
    fn former_app_requires_verified_absence_and_preserves_identity() {
        let mut old = app("Alpine Studio");
        old.id = "HKCU-Alpine".into();
        assert_eq!(scan_state(&old, &[], false), State::Installed);
        assert_eq!(scan_state(&old, &[], true), State::Unlisted);
        for mut reinstall in [app("Alpine Studio"), app("Different")] {
            if reinstall.name == "Different" {
                reinstall.id = "hkcu-alpine".into();
            }
            assert_eq!(scan_state(&old, &[reinstall], true), State::Installed);
        }
    }
    #[test]
    fn registered_location_must_be_rebuilt_under_an_approved_root() {
        let roots = [(Area::Shared, PathBuf::from(r"C:\Program Files"))];
        assert_eq!(
            registered_path(&roots, r"c:\program files\Vendor\Demo App\").unwrap(),
            PathBuf::from(r"C:\Program Files\Vendor\Demo App")
        );
        for path in [
            r"\\server\share\Demo",
            r"C:\Program Files",
            r"C:\Program Files 2\App",
            r"C:\Program Files\..\Windows",
            r"C:\Program Files\Vendor\Invalid:stream",
            r"C:\Program Files\Vendor\..\App",
            r"C:\Program Files\WindowsApps",
        ] {
            assert!(registered_path(&roots, path).is_none(), "{path}");
        }
        assert_eq!(
            browser("Mozilla Firefox (x64 en-US)"),
            Some(("Mozilla", "Firefox"))
        );
        assert!(!direct("Google Chrome"));
    }

    #[test]
    fn selective_cache_roundtrip_and_fail_closed_rechecks() {
        // The thread owns its entire profile. No real app, user data or machine
        // registration is read or changed by this fixture.
        std::thread::spawn(|| {
            use std::fs;
            let root = std::env::temp_dir().join(format!(
                "unlatch-deep-vault-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&root).unwrap();
            cleanup::set_test_profile(root.clone());
            let local = root.join("Local");
            let target = app("DeepFixture");
            let folder = local.join(&target.name);
            let cache = folder.join("GPUCache");
            let save = folder.join("progress.sav");
            fs::create_dir_all(&cache).unwrap();
            fs::create_dir(root.join("Roaming")).unwrap();
            fs::write(cache.join("chunk"), b"cache-bytes").unwrap();
            fs::write(&save, b"keep").unwrap();
            let progress = Progress::default();
            let discovered = files::discover(&local, &progress).unwrap();
            assert_eq!(discovered, [(target.name.clone(), false)]);
            let mut plan = Plan {
                app: target.clone(),
                state: State::Unlisted,
                rows: vec![],
                dependencies: BTreeSet::new(),
                total: Stats::default(),
                skipped: 0,
                command: None,
                matched_rule: None,
            };
            plan.directory(
                &local,
                PathSpec {
                    name: &target.name,
                    area: Area::Data,
                    publisher: None,
                    alias: false,
                },
                &[],
                &progress,
            )
            .unwrap();
            assert_eq!(plan.rows.len(), 2);
            assert_eq!(plan.total.bytes, 15);
            assert_eq!(plan.total.personal, 4);
            assert!(!eligible(&plan.rows[0], true));
            assert!(eligible(&plan.rows[1], true));
            let decision = || Decision {
                app: target.clone(),
                row: plan.rows[1].clone(),
                keep: true,
            };
            let complete = || Ok((Prefs::default(), vec![]));
            let inspect = || review_with(decision(), &progress, complete()).unwrap();
            let mut excluded = Prefs::default();
            excluded.protect_path(cache.to_str().unwrap()).unwrap();
            assert!(review_with(decision(), &progress, Ok((excluded.clone(), vec![]))).is_err());
            assert!(commit_with(inspect(), Ok((excluded, vec![]))).is_err());
            assert!(cache.exists());
            let incomplete = || Err("Hidden registrations unavailable".to_string());
            assert!(review_with(decision(), &progress, incomplete()).is_err());
            assert!(commit_with(inspect(), incomplete()).is_err());
            let mut protected = decision();
            protected.app.id = "HKCU\\Protected".into();
            let mut prefs = Prefs::default();
            prefs.locked.insert("hkcu\\protected".into());
            let Err(reason) = validate(&protected, Ok((prefs, vec![]))) else {
                panic!()
            };
            assert!(reason.contains("protected"));
            let mut hidden = app("Another app");
            hidden.hidden = true;
            hidden.location = cache.join("plugin").display().to_string();
            assert!(commit_with(inspect(), Ok((Prefs::default(), vec![hidden]))).is_err());
            let changed = inspect();
            fs::write(cache.join("new.sav"), b"personal").unwrap();
            assert!(commit_with(changed, complete()).is_err());
            assert_eq!(fs::read(cache.join("new.sav")).unwrap(), b"personal");
            fs::remove_file(cache.join("new.sav")).unwrap();
            commit_with(inspect(), complete()).unwrap();
            assert!(!cache.exists());
            assert_eq!(fs::read(&save).unwrap(), b"keep");
            let (backups, warnings) = cleanup::backups_with_warnings().unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(backups.len(), 1);
            assert_eq!(backups[0].original, cache);
            cleanup::restore(&backups[0]).unwrap();
            assert_eq!(fs::read(cache.join("chunk")).unwrap(), b"cache-bytes");
            assert_eq!(fs::read(&save).unwrap(), b"keep");
            assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
            assert!(
                root.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("unlatch-deep-vault-")
            );
            fs::remove_dir_all(root).unwrap();
        })
        .join()
        .unwrap();
    }

    #[test]
    fn shared_references_include_aliases_hidden_entries_and_nested_locations() {
        let target = app("Sample App");
        let path = Path::new(r"C:\Local\Sample App");
        let mut other = app("Hidden plugin");
        other.hidden = true;
        other.command = r#""C:\Local\Sample App\Bin\uninstall.exe" /S"#.into();
        assert_eq!(owners(&target, path, &[other.clone()]), ["Hidden plugin"]);
        other.command.clear();
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            other.icon = r#""%LocalAppData%\Sample App\app.exe",0"#.into();
            assert!(overlap(&PathBuf::from(&local).join("Sample App"), &other));
            other.icon.clear();
        }
        other.location = r#""c:\local\sample app\bin""#.into();
        assert!(overlap(path, &other));
        other.location = r"c:\local\sample app\bin".into();
        assert!(overlap(path, &other));
        other.location = r"c:\local\sample apple".into();
        assert!(!overlap(path, &other));
        other.location.clear();
        other.publisher = "Sample App, Inc.".into();
        assert_eq!(owners(&target, path, &[other]), ["Hidden plugin"]);
        assert!(same_name("Code", "Microsoft Visual Studio Code (User)"));
        assert!(same_name("VLC", "VLC media player"));
        assert!(same_name("Widget", "Widget 4.0"));
        assert!(!same_name("Widget", "Widgetry"));
    }

    #[test]
    fn a_rule_does_not_authorize_a_move_or_an_alias() {
        let target = app("Sample App");
        let path = Path::new(r"C:\Local\Sample App");
        for area in [Area::Shared, Area::Shortcut, Area::Temp, Area::Programs] {
            assert_eq!(
                access(&target, State::Unlisted, area, path, false, false),
                Access::View
            );
        }
        assert_eq!(
            access(&target, State::Unlisted, Area::Data, path, false, true),
            Access::View
        );
        assert_eq!(
            access(&target, State::Installed, Area::Data, path, true, false),
            Access::View
        );
        assert_eq!(
            access(&target, State::Broken, Area::Data, path, false, false),
            Access::View
        );
        assert_eq!(
            access(&target, State::Unlisted, Area::Data, path, true, false),
            Access::Cache
        );
        assert_eq!(
            access(
                &app("Code"),
                State::Unlisted,
                Area::Data,
                path,
                false,
                false
            ),
            Access::View
        );
    }

    #[test]
    fn keep_my_data_requires_unshared_complete_cache_without_private_hints() {
        let mut row = Row {
            path: "Cache".into(),
            reason: "",
            confidence: "",
            owners: vec![],
            stats: Stats::default(),
            access: Access::Cache,
            subcache: true,
        };
        assert!(eligible(&row, true));
        row.stats.hints = 1;
        assert!(!eligible(&row, true));
        row.stats.hints = 0;
        for access in [Access::Data, Access::Force] {
            row.access = access;
            assert!(!eligible(&row, true));
            assert!(eligible(&row, false));
        }
        row.stats.incomplete = true;
        assert!(!eligible(&row, false));
        row.stats.incomplete = false;
        row.owners.push("Unrelated".into());
        assert!(!eligible(&row, false));
    }

    #[test]
    fn a_disappearing_selection_cannot_be_forced() {
        let mut target = app("Sample App");
        target.id = "HKCU\\Demo".into();
        assert_eq!(state(&target, &[]), State::Installed);
        target.id.clear();
        assert_eq!(state(&target, &[]), State::Unlisted);
        assert_eq!(state(&target, &[app("Sample App (x86)")]), State::Installed);
    }
}
