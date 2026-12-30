//! Local, encrypted pairs. Names never become filenames. A selection carries
//! the revision the user saw, including a saved "after" if one exists.
use super::*;
const STORE: &str = "sessions.dat";
const MAX: usize = 12;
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
    pub(crate) fn label(&self) -> &str {
        Self::title(&self.name)
    }
    pub(crate) fn title(name: &str) -> &str {
        if name.is_empty() { LEGACY } else { name }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    revision: u64,
    name: String,
    before: Snapshot,
    after: Option<Snapshot>,
}
impl Pair {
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
    fn open(
        &self,
        preferred: Option<&str>,
        legacy: Option<(Snapshot, [u8; 32])>,
    ) -> Result<Option<Comparison>, String> {
        let mut choices: Vec<_> = self.pairs.iter().map(|p| p.name.clone()).collect();
        if legacy.is_some() {
            choices.push(String::new());
        }
        let Some(name) = preferred
            .filter(|n| choices.iter().any(|c| c == n))
            .or_else(|| choices.first().map(String::as_str))
        else {
            return Ok(None);
        };
        let mut comparison = if name.is_empty() {
            let (before, revision) = legacy.ok_or(CHANGED)?;
            Comparison::from_snapshots(&before, None, revision)
        } else {
            let pair = self.pairs.iter().find(|p| p.name == name).ok_or(CHANGED)?;
            let selected = pair.selection()?;
            let mut c =
                Comparison::from_snapshots(&pair.before, pair.after.as_ref(), selected.revision);
            c.selected = selected;
            c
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
        let i = book.checked_index(&selection)?;
        book.sequence = book.sequence.checked_add(1).ok_or(CHANGED)?;
        book.pairs[i].revision = book.sequence;
        book.pairs[i].after = Some(after);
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
