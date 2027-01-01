//! User-initiated review of missing local targets. These records deliberately
//! have no conversion to a cleanup row, command, shortcut or executable.
use super::{Progress, engine, files, rules, tag};
use crate::{
    cleanup,
    inventory::{self, Program},
    style::{accent, button, card, danger, heading, muted, note, tr},
    windows_tools::{paths, windows},
};
use egui::{Label, Ui};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
};
use windows_sys::Win32::UI::Shell::{
    CSIDL_APPDATA, CSIDL_COMMON_APPDATA, CSIDL_LOCAL_APPDATA, CSIDL_PROGRAM_FILES,
    CSIDL_PROGRAM_FILESX86,
};

const READER: &str = include_str!("references.ps1");

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize)]
enum Source {
    Service,
    Task,
    User,
    Machine,
}

impl Source {
    const ALL: [Self; 4] = [Self::Service, Self::Task, Self::User, Self::Machine];
    fn label(self) -> &'static str {
        match self {
            Self::Service => "Services",
            Self::Task => "Scheduled tasks",
            Self::User => "User environment",
            Self::Machine => "System environment",
        }
    }
}

#[derive(Deserialize)]
struct Entry {
    source: Source,
    name: String,
    path: String,
}

#[derive(Deserialize)]
struct Listing {
    items: Vec<Entry>,
    partial: BTreeSet<Source>,
}

#[derive(Default)]
pub(super) struct Report {
    missing: BTreeSet<(Source, String, PathBuf)>,
    checked: usize,
    partial: BTreeSet<Source>,
    skipped: bool,
}

struct Root {
    token: &'static str,
    dir: PathBuf,
}

fn ambiguous(text: &str) -> bool {
    text.chars().any(|c| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    })
}

// Only accept literal descendants of folders returned by Windows. Never
// substitute arbitrary variables or pass the raw target to a file API.
fn target(entry: &Entry, roots: &[Root]) -> Option<(PathBuf, PathBuf)> {
    if entry.name.is_empty()
        || entry.name.len() > 1040
        || ambiguous(&entry.name)
        || ambiguous(&entry.path)
    {
        return None;
    }
    let value = entry.path.trim();
    let value = match value.strip_prefix('"') {
        Some(v) => v.strip_suffix('"')?,
        None => value,
    }
    .trim_end_matches('\\');
    if value.len() > 4096 || value.contains(';') {
        return None;
    }
    let executable = matches!(entry.source, Source::Service | Source::Task);
    if executable && !value.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    for root in roots {
        for prefix in [root.dir.to_str()?, root.token] {
            if !value
                .get(..prefix.len())
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
            {
                continue;
            }
            let Some(parts) = value[prefix.len()..].strip_prefix('\\') else {
                continue;
            };
            let pieces: Vec<_> = parts.split('\\').collect();
            if pieces.len() > 12
                || (executable && pieces.len() < 2)
                || pieces
                    .iter()
                    .any(|s| s.is_empty() || s.contains(['%', '~']))
            {
                continue;
            }
            let Some(first) = pieces.first().filter(|s| rules::component(s)) else {
                continue;
            };
            let mut path = root.dir.clone();
            for piece in &pieces {
                // Reject path redirection syntax before constructing a Path.
                if piece.contains([':', '/', '"', '*', '?', '<', '>', '|'])
                    || piece.ends_with([' ', '.'])
                {
                    return None;
                }
                path.push(piece);
            }
            return Some((root.dir.join(first), path));
        }
    }
    None
}

fn missing(path: &Path) -> io::Result<bool> {
    paths::check_drive(path)?;
    // Pin existing ancestors without following links. Access failures,
    // invalid targets and reparse points are never evidence of absence.
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent."))?;
    let inspect = || {
        let _guards = cleanup::guard_path(parent)?;
        fs::symlink_metadata(path)
    };
    match inspect() {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e),
    }
}

fn review(
    listing: Listing,
    roots: &[Root],
    apps: &[Program],
    progress: &Progress,
    mut absent: impl FnMut(&Path) -> io::Result<bool>,
) -> Result<Report, String> {
    let mut report = Report {
        partial: listing.partial,
        ..Default::default()
    };
    for entry in listing.items {
        progress.check()?;
        progress.entries.fetch_add(1, Relaxed);
        let Some((base, path)) = target(&entry, roots) else {
            continue;
        };
        progress.places.fetch_add(1, Relaxed);
        let is_missing = match absent(&path) {
            Ok(value) => value,
            Err(_) => {
                report.partial.insert(entry.source);
                continue;
            }
        };
        report.checked += 1;
        if !is_missing {
            continue;
        }
        let app = Program {
            name: base
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        };
        if !engine::owners(&app, &base, apps).is_empty() {
            continue;
        }
        if report.missing.len() >= 256 {
            report.skipped = true;
            break;
        }
        report.missing.insert((entry.source, entry.name, path));
    }
    progress.check()?;
    Ok(report)
}

pub(super) fn scan(progress: &Progress) -> Result<Report, String> {
    progress.check()?;
    let mut roots = Vec::new();
    let mut skipped = false;
    for (token, id) in [
        ("%PROGRAMFILES%", CSIDL_PROGRAM_FILES),
        ("%PROGRAMFILES(X86)%", CSIDL_PROGRAM_FILESX86),
        ("%PROGRAMDATA%", CSIDL_COMMON_APPDATA),
        ("%LOCALAPPDATA%", CSIDL_LOCAL_APPDATA),
        ("%APPDATA%", CSIDL_APPDATA),
    ] {
        let Ok(dir) = files::known(id) else {
            skipped = true;
            continue;
        };
        if id == CSIDL_LOCAL_APPDATA {
            roots.push(Root {
                token: r"%LOCALAPPDATA%\Programs",
                dir: dir.join("Programs"),
            });
        }
        roots.push(Root { token, dir });
    }
    let unavailable = "Windows could not read system references.";
    let text = windows::run(READER, "", "").map_err(|_| unavailable)?;
    progress.check()?;
    let listing: Listing = serde_json::from_str(&text).map_err(|_| unavailable)?;
    let apps = inventory::checked_list()?;
    let mut report = review(listing, &roots, &apps, progress, missing)?;
    report.skipped |= skipped;
    Ok(report)
}

pub(super) fn show(ui: &mut Ui, report: Option<&Report>, search: &mut String, focus: bool) -> bool {
    let mut start = false;
    card().inner_margin(14).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            heading(ui, "Find missing app targets", 17.);
            tag(ui, "Read only", muted());
        });
        note(ui, "Checks stopped services, scheduled tasks and saved PATH, *_HOME, *_ROOT and *_DIR entries with Windows PowerShell.");
        note(ui, "Only local paths under Program Files, ProgramData and AppData are checked. Installed apps can hide shared matches.");
        start = button(ui, "Check system references", true).clicked();
    });
    let Some(report) = report else {
        return start;
    };
    ui.add_space(8.);
    let query = if report.missing.is_empty() {
        String::new()
    } else {
        super::result_query(ui, search, focus)
    };
    let matches: Vec<_> = report
        .missing
        .iter()
        .filter(|(source, name, path)| {
            super::matches_result(&query, name, path)
                || crate::i18n::matches_label(source.label(), &query)
        })
        .collect();
    ui.horizontal_wrapped(|ui| {
        heading(
            ui,
            format!("{}  ·  {}", tr("Paths checked"), report.checked),
            16.,
        );
        tag(
            ui,
            &format!(
                "{}  ·  {} / {}",
                tr("Missing targets"),
                matches.len(),
                report.missing.len()
            ),
            accent(),
        );
    });
    if report.skipped || !report.partial.is_empty() {
        ui.colored_label(
            danger(),
            tr("Results are incomplete. Some locations could not be checked."),
        );
    }
    if report.missing.is_empty() {
        note(ui, "No missing targets found in the checked paths.");
    } else if matches.is_empty() {
        note(ui, "No matching items.");
    } else {
        note(
            ui,
            "A missing path may be temporary. Check the original app before changing anything in Windows.",
        );
    }
    for source in Source::ALL {
        let found = matches
            .iter()
            .copied()
            .filter(|(kind, _, _)| *kind == source);
        let count = found.clone().count();
        ui.add_space(6.);
        ui.horizontal_wrapped(|ui| {
            heading(ui, format!("{}  ·  {count}", tr(source.label())), 15.);
            if report.partial.contains(&source) {
                tag(ui, "Incomplete", danger());
            }
        });
        for (_, name, path) in found {
            ui.add(Label::new(egui::RichText::new(name).strong()).wrap());
            ui.add(
                Label::new(egui::RichText::new(path.display().to_string()).color(muted())).wrap(),
            );
            ui.separator();
        }
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtering_system_references_keeps_partial_markers_and_source_counts_visible() {
        let report = Report {
            missing: [
                (
                    Source::Service,
                    "Local service".into(),
                    r"C:\Apps\Éditeur\agent.exe".into(),
                ),
                (
                    Source::Task,
                    "Local task".into(),
                    r"C:\Apps\Tasks\update.exe".into(),
                ),
            ]
            .into_iter()
            .collect(),
            partial: [Source::Task].into_iter().collect(),
            checked: 9,
            skipped: false,
        };
        let ctx = egui::Context::default();
        crate::style::setup(&ctx);
        for (needle, expected) in [
            ("Services", true),
            (r#""C:/apps/éditeur/agent.exe""#, true),
            ("Unrelated", false),
        ] {
            let mut text = needle.to_string();
            let out = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(!show(ui, Some(&report), &mut text, false));
                });
            });
            let has = |s: &str| {
                out.shapes.iter().any(
                    |shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == s),
                )
            };
            assert!(has("Incomplete") && has("Paths checked  ·  9"));
            assert_eq!(has("Local service"), expected);
            assert!(!has("Local task"));
            assert_eq!(has("No matching items."), !expected);
            assert_eq!(report.missing.len(), 2);
        }
    }

    fn entry(source: Source, s: &str) -> Entry {
        Entry {
            source,
            name: "Fixture".into(),
            path: s.into(),
        }
    }
    fn roots() -> Vec<Root> {
        vec![Root {
            token: "%PROGRAMFILES%",
            dir: r"C:\Program Files".into(),
        }]
    }
    fn listing(items: Vec<Entry>) -> Listing {
        Listing {
            items,
            partial: Default::default(),
        }
    }
    #[test]
    #[ignore = "Runs the read-only PowerShell parser against synthetic service and task metadata"]
    fn reader_never_returns_arguments_or_system_tasks() {
        let fixture = r#"
function Get-CimInstance {
    [pscustomobject]@{Name='Test';PathName='"C:\Program Files\Aster\foo.exe" -ignored'}
    [pscustomobject]@{Name='Loose';PathName='C:\Program Files\Aster\unknown.exe -ignored'}
}
function Get-ScheduledTask {
    $action=[pscustomobject]@{Execute='C:\Program Files\Aster\task.exe';Arguments='-ignored'}
    [pscustomobject]@{TaskName='Test';TaskPath='\';Actions=@($action);State='Ready'}
    [pscustomobject]@{TaskName='Ignored';TaskPath='\Microsoft\Windows\';Actions=@($action);State='Ready'}
}
"#;
        let reader = READER
            .lines()
            .filter(|s| !s.starts_with("Read-PathVariables "))
            .collect::<Vec<_>>()
            .join("\n");
        let text = windows::run(&format!("{fixture}\n{reader}"), "", "").unwrap();
        let listing: Listing = serde_json::from_str(&text).unwrap();
        assert!(listing.partial.is_empty());
        assert_eq!(listing.items.len(), 2);
        assert_eq!(listing.items[0].path, r"C:\Program Files\Aster\foo.exe");
        assert_eq!(listing.items[1].path, r"C:\Program Files\Aster\task.exe");
        assert!(!text.contains("ignored"));
    }

    #[test]
    fn paths_require_known_roots_dedicated_folders_and_exact_executables() {
        let roots = roots();
        let item = entry(
            Source::Service,
            r#""%ProgramFiles%\Aster Paint\service.exe""#,
        );
        let (base, path) = target(&item, &roots).unwrap();
        assert_eq!(base, Path::new(r"C:\Program Files\Aster Paint"));
        assert_eq!(path, base.join("service.exe"));
        for raw in [
            r"\\server\share\Aster\run.exe",
            r"C:\Program Files2\Aster\run.exe",
            r"%OTHER%\Aster\run.exe",
            r"C:\Program Files\Aster\..\run.exe",
            r"C:\Program Files\Aster\run.exe /silent",
            r"C:\Program Files\Aster\file.ps1",
            r"C:\Program Files\Aster\run:stream.exe",
            r"C:\Program Files\Aster\%OTHER%\run.exe",
            r#"C:\Program Files\Aster\a.exe" "C:\Other\test.exe"#,
            r"C:\Program Files\WindowsApps\run.exe",
        ] {
            assert!(target(&entry(Source::Task, raw), &roots).is_none(), "{raw}");
        }
    }

    #[test]
    fn only_missing_unowned_paths_are_reported_and_partial_sources_are_visible() {
        let list = listing(vec![
            entry(Source::User, r"C:\Program Files\Aster\bin"),
            entry(Source::User, r"C:\Program Files\Aster\bin"),
            entry(Source::Machine, r"C:\Program Files\Owned\bin"),
            entry(Source::Machine, r"C:\Program Files\Locked\bin"),
            entry(Source::Task, r"C:\Program Files\Aster\present.exe"),
            entry(Source::Task, r"C:\Program Files\Aster\gone.exe"),
            entry(Source::Service, r"C:\Program Files\Aster\service.exe"),
        ]);
        let hidden = Program {
            hidden: true,
            location: r"C:\Program Files\Owned\subdir".into(),
            ..Default::default()
        };
        let report = review(list, &roots(), &[hidden], &Progress::default(), |path| {
            if path.starts_with(r"C:\Program Files\Locked") {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Ok(!path.ends_with("present.exe"))
        })
        .unwrap();
        assert_eq!(report.checked, 6);
        assert_eq!(report.missing.len(), 3);
        assert_eq!(report.partial, BTreeSet::from([Source::Machine]));
        assert!(
            report
                .missing
                .iter()
                .all(|(source, _, _)| *source != Source::Machine)
        );
    }

    #[test]
    fn cancellation_prevents_probes() {
        let p = Progress::default();
        p.stop.store(true, Relaxed);
        assert!(
            review(
                listing(vec![entry(Source::User, r"C:\Program Files\Aster")]),
                &roots(),
                &[],
                &p,
                |_| panic!()
            )
            .is_err()
        );
    }

    #[test]
    #[ignore = "Reads local services, tasks and selected path settings without changing them"]
    fn windows_reader_returns_valid_data() {
        let text = windows::run(READER, "", "").unwrap();
        let listing: Listing = serde_json::from_str(&text).unwrap();
        assert!(listing.items.len() <= 4096);
        assert!(listing.partial.is_empty(), "{:?}", listing.partial);
        assert!(
            listing
                .items
                .iter()
                .any(|item| item.source == Source::Machine)
        );
        let report = scan(&Progress::default()).unwrap();
        assert!(report.checked > 0);
    }
}
