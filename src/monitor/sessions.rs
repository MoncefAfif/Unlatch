//! Local encrypted timelines. Names never become filenames. A selection
//! commits to the complete timeline, including readings outside the view.
use super::*;
const STORE: &str = "sessions.dat";
const MAX: usize = 12;
const RETAINED: usize = 8;
const LEGACY: &str = "Earlier snapshot";
const CHANGED: &str =
    "This session changed in another window. Reload sessions and review it again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub(crate) name: String,
    revision: [u8; 32],
}
impl Selection {
    pub(super) fn legacy(revision: [u8; 32]) -> Self {
        Self {
            name: String::new(),
            revision,
        }
    }
    pub(crate) fn label(&self) -> String {
        Self::title(&self.name)
    }
    pub(crate) fn title(name: &str) -> String {
        if name.is_empty() {
            tr(LEGACY)
        } else {
            name.to_owned()
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    revision: u64,
    name: String,
    before: Snapshot,
    after: Option<Snapshot>,
    // Older formats have just "before" and "after". Preserve both on
    // migration. Evict only a previous follow-up, never the baseline.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    earlier: Vec<Snapshot>,
}
impl Pair {
    fn view(&self, span: Option<(usize, usize)>) -> Result<Comparison, String> {
        let readings: Vec<_> = std::iter::once(&self.before)
            .chain(&self.earlier)
            .chain(&self.after)
            .collect();
        let (from, to) = span.unwrap_or((0, readings.len() - 1));
        if to >= readings.len() || (span.is_some() && from >= to) {
            return Err(CHANGED.into());
        }
        let selection = self.selection()?;
        let after = (to > from).then(|| readings[to]);
        let mut view = Comparison::from_snapshots(readings[from], after, selection.revision);
        view.selected = selection;
        view.readings = readings.iter().map(|s| s.taken).collect();
        view.span = (from, to);
        Ok(view)
    }

    fn selection(&self) -> Result<Selection, String> {
        let data = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        Ok(Selection {
            name: self.name.clone(),
            revision: Sha256::digest(data).into(),
        })
    }
}
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Archive {
    // Recreating a same-name session within one second can produce identical
    // inventory bytes. Keep a sequence even after the final pair is removed.
    sequence: u64,
    pairs: Vec<Pair>,
}
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name == name.trim()
        && safe(name)
        && name.chars().count() <= 48
        && !name.eq_ignore_ascii_case(LEGACY)
}
impl Archive {
    fn decode(data: Option<Vec<u8>>) -> Result<Self, String> {
        let Some(data) = data else {
            return Ok(Self::default());
        };
        const INVALID: &str = "Invalid saved installation sessions.";
        let book: Self = serde_json::from_slice(&data).map_err(|_| INVALID)?;
        if book.pairs.len() > MAX
            || !book.pairs.iter().enumerate().all(|(i, p)| {
                (1..=book.sequence).contains(&p.revision)
                    && valid_name(&p.name)
                    && p.before.valid()
                    && p.after.as_ref().is_none_or(Snapshot::valid)
                    && p.earlier.len() < RETAINED
                    && (p.earlier.is_empty() || p.after.is_some())
                    && p.earlier.iter().all(Snapshot::valid)
                    && !book.pairs[..i]
                        .iter()
                        .any(|other| other.name.to_lowercase() == p.name.to_lowercase())
            })
        {
            return Err(INVALID.into());
        }
        Ok(book)
    }
    fn create(&mut self, name: String, before: Snapshot) -> Result<String, String> {
        if self.pairs.len() >= MAX {
            return Err("All 12 sessions are in use. Clear a saved snapshot first.".into());
        }
        let exists = |label: &str| {
            self.pairs
                .iter()
                .any(|p| p.name.to_lowercase() == label.to_lowercase())
        };
        let name = if name.trim().is_empty() {
            (1..=MAX)
                .map(|n| format!("Session {n}"))
                .find(|n| !exists(n))
                .ok_or("Choose a different session name.")?
        } else {
            name.trim().to_owned()
        };
        if !valid_name(&name) || exists(&name) {
            return Err("Choose a different session name (up to 48 characters).".into());
        }
        self.sequence = self.sequence.checked_add(1).ok_or(CHANGED)?;
        self.pairs.insert(
            0,
            Pair {
                revision: self.sequence,
                name: name.clone(),
                before,
                after: None,
                earlier: Vec::new(),
            },
        );
        Ok(name)
    }
    fn checked_index(&self, selected: &Selection) -> Result<usize, String> {
        let i = self
            .pairs
            .iter()
            .position(|p| p.name == selected.name)
            .ok_or(CHANGED)?;
        if self.pairs[i].selection()? != *selected {
            return Err(CHANGED.into());
        }
        Ok(i)
    }

    fn append(&mut self, selected: &Selection, after: Snapshot) -> Result<(), String> {
        let index = self.checked_index(selected)?;
        self.sequence = self.sequence.checked_add(1).ok_or(CHANGED)?;
        let pair = &mut self.pairs[index];
        pair.revision = self.sequence;
        if let Some(previous) = pair.after.replace(after) {
            pair.earlier.push(previous);
            if pair.earlier.len() >= RETAINED {
                pair.earlier.remove(0);
            }
        }
        Ok(())
    }

    fn choices(&self, legacy: bool) -> Vec<String> {
        let mut choices: Vec<_> = self.pairs.iter().map(|p| p.name.clone()).collect();
        if legacy {
            choices.push(String::new());
        }
        choices
    }

    fn historical(
        &self,
        selected: &Selection,
        from: usize,
        to: usize,
        legacy: bool,
    ) -> Result<Comparison, String> {
        let i = self.checked_index(selected)?;
        let mut view = self.pairs[i].view(Some((from, to)))?;
        view.choices = self.choices(legacy);
        Ok(view)
    }
    fn open(
        &self,
        preferred: Option<&str>,
        legacy: Option<(Snapshot, [u8; 32])>,
    ) -> Result<Option<Comparison>, String> {
        let choices = self.choices(legacy.is_some());
        let Some(name) = preferred.or_else(|| choices.first().map(String::as_str)) else {
            return Ok(None);
        };
        let mut comparison = if name.is_empty() {
            let (before, revision) = legacy.ok_or(CHANGED)?;
            Comparison::from_snapshots(&before, None, revision)
        } else {
            let pair = self.pairs.iter().find(|p| p.name == name).ok_or(CHANGED)?;
            pair.view(None)?
        };
        comparison.choices = choices;
        Ok(Some(comparison))
    }
}

// Read, check the reviewed revision, modify and seal while holding the same
// exclusive handle. Capture system inventory outside the critical section.
fn update(
    change: impl FnOnce(&mut Archive) -> Result<Option<String>, String>,
) -> Result<Option<Comparison>, String> {
    let legacy = Snapshot::load()?;
    let mut view = None;
    history::update_local(STORE, |data| {
        let mut archive = Archive::decode(data).map_err(io::Error::other)?;
        let selected = change(&mut archive).map_err(io::Error::other)?;
        view = archive
            .open(selected.as_deref(), legacy)
            .map_err(io::Error::other)?;
        let bytes = serde_json::to_vec(&archive)?;
        if bytes.len() > 32 * 1024 * 1024 {
            return Err(io::Error::other(
                "Installation sessions exceed 32 MiB. Clear an older snapshot and try again.",
            ));
        }
        Ok(bytes)
    })
    .map_err(|e| e.to_string())?;
    Ok(view)
}

fn read() -> Result<Archive, String> {
    Archive::decode(history::read_local(STORE).map_err(|e| e.to_string())?)
}
pub(crate) fn load(preferred: Option<&str>) -> Result<Option<Comparison>, String> {
    read()?.open(preferred, Snapshot::load()?)
}
// Only an explicit reload may fall back to another available session.
pub(crate) fn reload(preferred: Option<&str>) -> Result<Option<Comparison>, String> {
    let archive = read()?;
    let legacy = Snapshot::load()?;
    let available = preferred.filter(|name| {
        if name.is_empty() {
            legacy.is_some()
        } else {
            archive.pairs.iter().any(|pair| pair.name == *name)
        }
    });
    archive.open(available, legacy)
}
pub(crate) fn historical(
    selected: Selection,
    from: usize,
    to: usize,
) -> Result<Comparison, String> {
    read()?.historical(&selected, from, to, Snapshot::load()?.is_some())
}
pub(crate) fn capture(name: String) -> Result<Option<Comparison>, String> {
    let before = Snapshot::read()?;
    update(|book| book.create(name, before).map(Some))
}
pub(crate) fn compare(selection: Selection) -> Result<Option<Comparison>, String> {
    let after = Snapshot::read()?;
    if selection.name.is_empty() {
        let (before, revision) = Snapshot::load()?.ok_or(CHANGED)?;
        if revision != selection.revision {
            return Err(CHANGED.into());
        }
        let mut c = Comparison::from_snapshots(&before, Some(&after), revision);
        c.choices.extend(read()?.pairs.into_iter().map(|p| p.name));
        return Ok(Some(c));
    }
    update(|book| {
        book.append(&selection, after)?;
        Ok(Some(selection.name))
    })
}
pub(crate) fn clear(selection: Selection) -> Result<Option<Comparison>, String> {
    if selection.name.is_empty() {
        history::clear_snapshot(selection.revision).map_err(|e| e.to_string())?;
        return load(None);
    }
    update(|book| {
        let i = book.checked_index(&selection)?;
        book.pairs.remove(i);
        Ok(None)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample(taken: u64) -> Snapshot {
        Snapshot {
            format: 1,
            taken,
            sources: Default::default(),
        }
    }
    #[test]
    fn opening_a_missing_session_never_substitutes_another_comparison() {
        let mut book = Archive::default();
        book.create("Editor".into(), sample(1)).unwrap();
        assert_eq!(book.open(Some("Music"), None).unwrap_err(), CHANGED);
        assert_eq!(book.open(Some(""), None).unwrap_err(), CHANGED);
        assert_eq!(
            book.open(None, None).unwrap().unwrap().selected.name,
            "Editor"
        );
    }

    #[test]
    fn named_pairs_survive_reload_and_reject_stale_comparisons_and_clears() {
        let mut book = Archive::default();
        book.create("Editor".into(), sample(1)).unwrap();
        let first = book.open(None, None).unwrap().unwrap().selected;
        book.create("Music".into(), sample(2)).unwrap();
        let index = book.checked_index(&first).unwrap();
        let mut after = sample(3);
        after.sources[0].insert("program", "Editor".into(), "1".into());
        book.pairs[index].after = Some(after);
        assert!(book.checked_index(&first).is_err());
        let mut reopened = Archive::decode(Some(serde_json::to_vec(&book).unwrap())).unwrap();
        let view = reopened
            .open(Some("Editor"), Some((sample(5), [1; 32])))
            .unwrap()
            .unwrap();
        assert!(view.compared());
        assert_eq!(view.groups[0].added, ["Editor  ·  1"]);
        assert_eq!(view.choices, ["Music", "Editor", ""]);
        assert!(reopened.checked_index(&first).is_err());
        let index = reopened.checked_index(&view.selected).unwrap();
        reopened.pairs.remove(index);
        let mut replacement = sample(1);
        replacement.sources[0].partial = true;
        reopened.create("Editor".into(), replacement).unwrap();
        assert!(reopened.checked_index(&first).is_err());
        assert!(reopened.checked_index(&view.selected).is_err());
        assert_eq!(
            reopened.open(Some("Music"), None).unwrap().unwrap().before,
            2
        );
        assert_eq!(
            reopened
                .open(Some(""), Some((sample(5), [1; 32])))
                .unwrap()
                .unwrap()
                .before,
            5
        );
    }
    #[test]
    fn original_pair_upgrades_and_earlier_readings_are_selectable_after_restart() {
        let mut original = Archive::default();
        original.create("Editor".into(), sample(10)).unwrap();
        let mut old_after = sample(20);
        old_after.sources[0].insert("a", "Editor".into(), "1".into());
        original.pairs[0].after = Some(old_after);
        let raw = serde_json::to_vec(&original).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("earlier"));
        let mut book = Archive::decode(Some(raw)).unwrap();
        let old = book.open(None, None).unwrap().unwrap();
        let mut update = sample(30);
        update.sources[0].insert("a", "Editor".into(), "2".into());
        book.append(&old.selected, update).unwrap();
        assert!(book.historical(&old.selected, 0, 1, false).is_err());
        assert!(book.append(&old.selected, sample(40)).is_err());
        book.create("Browser".into(), sample(40)).unwrap();
        let reopened = Archive::decode(Some(serde_json::to_vec(&book).unwrap())).unwrap();
        let current = reopened.open(Some("Editor"), None).unwrap().unwrap();
        assert_eq!(current.readings, [10, 20, 30]);
        assert_eq!(current.span, (0, 2));
        let initial = reopened.historical(&current.selected, 0, 1, false).unwrap();
        assert_eq!(initial.groups[0].added, ["Editor  ·  1"]);
        let revision = reopened.historical(&current.selected, 1, 2, true).unwrap();
        assert_eq!(revision.choices, ["Browser", "Editor", ""]);
        assert_eq!((revision.before, revision.after), (20, Some(30)));
        assert_eq!(
            revision.groups[0].changed,
            [("Editor  ·  1".into(), "Editor  ·  2".into())]
        );
        for (a, b) in [(1, 1), (2, 1), (0, 3), (usize::MAX, usize::MAX)] {
            assert!(reopened.historical(&current.selected, a, b, false).is_err());
        }
    }

    #[test]
    fn retention_preserves_baseline_and_refuses_invalid_history() {
        let mut book = Archive::default();
        book.create("Editor".into(), sample(1)).unwrap();
        for reading in 2..=11 {
            let choice = book.pairs[0].selection().unwrap();
            book.append(&choice, sample(reading)).unwrap();
        }
        let view = book.open(None, None).unwrap().unwrap();
        assert_eq!(view.readings, [1, 4, 5, 6, 7, 8, 9, 10, 11]);
        book.pairs[0].earlier.push(sample(12));
        assert!(Archive::decode(Some(serde_json::to_vec(&book).unwrap())).is_err());
        book.pairs[0].earlier.pop();
        book.pairs[0].earlier[2].format = 3;
        assert!(Archive::decode(Some(serde_json::to_vec(&book).unwrap())).is_err());
        book.pairs[0].earlier[2].format = 1;
        book.pairs[0].after = None;
        assert!(Archive::decode(Some(serde_json::to_vec(&book).unwrap())).is_err());
    }

    #[test]
    fn identical_recreated_session_has_a_new_identity() {
        let mut book = Archive::default();
        book.create("Editor".into(), sample(1)).unwrap();
        let old = book.pairs.remove(0).selection().unwrap();
        book.create("Editor".into(), sample(1)).unwrap();
        assert!(book.checked_index(&old).is_err());
    }

    #[test]
    fn session_archive_limits_and_invalid_records_are_enforced() {
        let mut book = Archive::default();
        assert_eq!(book.create(String::new(), sample(1)).unwrap(), "Session 1");
        for invalid in [
            "session 1",
            "Earlier snapshot",
            "two\nlines",
            &"a".repeat(49),
        ] {
            assert!(book.create(invalid.into(), sample(1)).is_err());
        }
        for _ in 1..MAX {
            book.create(String::new(), sample(1)).unwrap();
        }
        assert!(book.create(String::new(), sample(2)).is_err());
        book.pairs[0].after = Some(sample(0));
        assert!(Archive::decode(Some(serde_json::to_vec(&book).unwrap())).is_err());
        assert!(Archive::decode(Some(vec![0])).is_err());
    }
}
