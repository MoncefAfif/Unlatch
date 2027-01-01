//! Session identity is recorded at creation, never inferred from similar
//! timestamps or display names. The ID groups backups but grants no access.
use super::*;
use crate::model::Job;
use std::cell::Cell;

thread_local! {
    // App::start spawns a fresh disposable worker for each job.
    static SESSION: Cell<Option<u64>> = const { Cell::new(None) };
}

fn new_session() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .try_into()
        .unwrap_or(u64::MAX);
    // Windows clocks may repeat the same tick for two successive scans.
    LAST.fetch_max(time, Ordering::Relaxed);
    LAST.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn set_session(session: Option<u64>) {
    SESSION.set(session);
}

pub(crate) fn current_session() -> u64 {
    SESSION.get().unwrap_or_else(new_session)
}

impl Tools {
    pub(crate) fn session_for(&mut self, job: &Job) -> Option<u64> {
        let app = match job {
            Job::Scan(app) | Job::Uninstall(app) | Job::BatchLaunch(app, _) => {
                self.session = Some((app.id.clone(), app.name.clone(), new_session()));
                return None;
            }
            Job::Move(app, ..) | Job::RemoveKey(app, _) => app,
            _ => return None,
        };
        if let Some((id, name, session)) = &self.session
            && id == &app.id
            && name == &app.name
        {
            return Some(*session);
        }
        let session = new_session();
        self.session = Some((app.id.clone(), app.name.clone(), session));
        Some(session)
    }
}

impl Entry {
    pub(super) fn session(&self) -> Option<u64> {
        match self {
            Self::Folder(f) => f.session,
            Self::Key(k) => k.session,
        }
    }

    pub(super) fn inspect(&self) -> Result<Destination, String> {
        match self {
            Self::Folder(backup) => {
                let review = cleanup::restore_preview(backup.clone())?;
                match review.conflict {
                    Some(reason) => Ok(Destination::Alternative {
                        path: review.destination,
                        reason,
                    }),
                    None => Ok(Destination::Original),
                }
            }
            Self::Key(backup) => registry::check_restore(backup).map(|_| Destination::Original),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Destination {
    Original,
    Alternative { path: PathBuf, reason: String },
}

#[derive(Clone, Debug)]
pub(crate) struct Checked {
    pub(super) entry: Entry,
    pub(super) target: Result<Destination, String>,
    pub(super) selected: bool,
}

impl Checked {
    pub(super) fn new(entry: Entry) -> Self {
        let target = entry.inspect();
        // An alternate path always requires a separate opt-in.
        let selected = matches!(target, Ok(Destination::Original));
        Self {
            entry,
            target,
            selected,
        }
    }

    fn destination_key(&self) -> Option<PathBuf> {
        match &self.target {
            Ok(Destination::Original) => Some(self.entry.destination_key()),
            Ok(Destination::Alternative { path, .. }) if matches!(self.entry, Entry::Folder(_)) => {
                Some(PathBuf::from(path.to_string_lossy().to_lowercase()))
            }
            _ => None,
        }
    }
}

// Recheck the complete selected set before the first write. An item can still
// change during restoration, so the per-item routines also repeat checks.
fn validate(
    entries: &[Checked],
    inspect: impl Fn(&Entry) -> Result<Destination, String>,
) -> Result<(), String> {
    let originals: Vec<_> = entries.iter().map(|r| r.entry.clone()).collect();
    let mut seen = Vec::new();
    if !valid_set(&originals) {
        return Err("Invalid recovery selection. Review the backups again.".into());
    }
    for row in entries {
        let key = row.destination_key().ok_or("Review the backups again.")?;
        if !row.selected || overlaps(&seen, &key) {
            return Err("Invalid recovery selection. Review the backups again.".into());
        }
        let current = inspect(&row.entry)
            .map_err(|reason| format!("{} — {reason}", row.entry.destination()))?;
        if row.target.as_ref().ok() != Some(&current) {
            return Err("A restore destination changed. Review the backups again.".into());
        }
        seen.push(key);
    }
    Ok(())
}

pub(super) fn restore_group(entries: Vec<Checked>) -> Summary {
    if let Err(reason) = validate(&entries, Entry::inspect) {
        return Summary {
            failures: vec![reason],
            ..Default::default()
        };
    }
    let targets: Vec<_> = entries.iter().map(|row| row.entry.clone()).collect();
    let alternate = |entry: &Entry| {
        entries.iter().find_map(|row| match &row.target {
            Ok(Destination::Alternative { path, .. }) if entry == &row.entry => Some(path),
            _ => None,
        })
    };
    let mut folders = Vec::new();
    let mut report = restore_each(
        &targets,
        |entry| {
            if let (Entry::Folder(backup), Some(path)) = (entry, alternate(entry)) {
                cleanup::restore_aside(backup, path)?;
                folders.push(path.clone());
                Ok(())
            } else {
                entry.restore()
            }
        },
        |entry, ok| match alternate(entry) {
            Some(path) => history::record(
                entry.app(),
                "Restore to new folder",
                &path.display().to_string(),
                ok,
            ),
            None => entry.record(ok),
        },
    );
    report.restored_folders = folders;
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(entry: Entry) -> Checked {
        Checked {
            entry,
            selected: true,
            target: Ok(Destination::Original),
        }
    }

    #[test]
    fn session_id_follows_the_scan_across_folders_and_registry_but_not_rescans() {
        let mut tools = Tools::default();
        let app = crate::Program {
            name: "Alpine Studio".into(),
            ..Default::default()
        };
        let scan = Job::Scan(app.clone());
        let folders = Job::Move(app.clone(), vec![], cleanup::FolderMode::Whole);
        let key = Job::RemoveKey(app, registry::example().item);
        tools.session_for(&scan);
        let first = tools.session_for(&folders).unwrap();
        assert_eq!(tools.session_for(&key), Some(first));
        tools.session_for(&scan);
        assert_ne!(tools.session_for(&key), Some(first));
    }

    #[test]
    fn conflicts_detected_before_any_restore_or_if_an_alternate_changes() {
        let mut entries = vec![
            row(Entry::Folder(cleanup::sample_backup())),
            row(Entry::Key(registry::example())),
        ];
        assert!(validate(&entries, |_| Ok(Destination::Original)).is_ok());
        assert!(
            validate(&entries, |e| match e {
                Entry::Folder(_) => Ok(Destination::Original),
                Entry::Key(_) => Err("In use".into()),
            })
            .is_err()
        );
        entries[0].target = Ok(Destination::Alternative {
            path: PathBuf::from(r"C:\Demo\New"),
            reason: "Occupied".into(),
        });
        assert!(validate(&entries, |_| Ok(Destination::Original)).is_err());
        entries[1].selected = false;
        assert!(
            validate(&entries, |e| if let Entry::Folder(_) = e {
                entries[0].target.clone()
            } else {
                Ok(Destination::Original)
            })
            .is_err()
        );
    }
}
