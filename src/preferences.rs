//! Settings shared between releases. Only display preferences travel with a portable copy.
use crate::{App, Dialog, Program, history, i18n::Language, style::Theme};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::PathBuf};

const MAX_LOCKS: usize = 10_000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Prefs {
    pub theme: Theme,
    pub language: Language,
    pub reminder_days: u32,
    pub updates: bool,
    pub auto_install: bool,
    pub locked: BTreeSet<String>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub exclusions: BTreeSet<String>,
    #[serde(skip)]
    pub portable: bool,
    #[serde(skip)]
    pub failed: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            reminder_days: 30,
            theme: Theme::default(),
            language: Language::default(),
            updates: false,
            auto_install: false,
            locked: BTreeSet::new(),
            exclusions: BTreeSet::new(),
            portable: false,
            failed: false,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Appearance {
    theme: Theme,
    language: Language,
}

fn portable_dir() -> Result<PathBuf, String> {
    let mut path = std::env::current_exe().map_err(|e| e.to_string())?;
    if !path.pop() {
        return Err("Cannot locate the app folder.".into());
    }
    Ok(path)
}
impl Prefs {
    pub fn protected_id(&self, id: &str) -> bool {
        self.failed || self.locked.contains(&id.to_lowercase())
    }
    pub fn protected(&self, app: &Program) -> bool {
        self.protected_id(&app.id)
    }
    pub fn local() -> Result<Self, String> {
        let Some(data) = history::read_local("settings.dat").map_err(|e| e.to_string())? else {
            return Ok(Self::default());
        };
        let prefs: Self =
            serde_json::from_slice(&data).map_err(|_| "Invalid local settings file.")?;
        if prefs.exclusions.len() > 500
            || prefs
                .exclusions
                .iter()
                .any(|s| !crate::exclusions::valid(s))
            || prefs.locked.len() > MAX_LOCKS
            || prefs.reminder_days > 3650
        {
            return Err("Invalid settings.".into());
        }
        Ok(prefs)
    }
    fn local_save(&self, previous: &Self) -> Result<(), String> {
        if self.failed {
            return Err(
                "Settings could not be read. Restore your settings file before making changes."
                    .into(),
            );
        }
        if cfg!(any(feature = "preview", test)) {
            return Ok(());
        }
        history::update_local("settings.dat", |raw| {
            let disk: Prefs = raw
                .as_deref()
                .map(serde_json::from_slice)
                .transpose()?
                .unwrap_or_default();
            if disk.locked != previous.locked
                || disk.exclusions != previous.exclusions
                || disk.updates != previous.updates
                || disk.auto_install != previous.auto_install
                || disk.reminder_days != previous.reminder_days
            {
                return Err(std::io::Error::other(
                    "Settings changed in another window. Reopen Unlatch before changing settings.",
                ));
            }
            Ok(serde_json::to_vec(self)?)
        })
        .map_err(|e| e.to_string())
    }
    fn portable_read(&mut self) -> Result<(), String> {
        let dir = portable_dir()?;
        if !dir
            .join("Unlatch.settings.json")
            .try_exists()
            .map_err(|e| e.to_string())?
        {
            return Ok(());
        }
        if let Some(data) = history::read_portable(&dir).map_err(|e| e.to_string())? {
            let a: Appearance = serde_json::from_slice(&data)
                .map_err(|_| "Invalid portable appearance settings.")?;
            self.language = a.language;
            self.theme = a.theme;
            self.portable = true;
        }
        Ok(())
    }
    pub fn portable_save(&self) -> Result<(), String> {
        if cfg!(any(feature = "preview", test)) {
            return Err("Sample mode cannot write portable settings.".into());
        }
        let data = serde_json::to_vec_pretty(&Appearance {
            language: self.language,
            theme: self.theme,
        })
        .map_err(|e| e.to_string())?;
        history::write_portable(&portable_dir()?, &data).map_err(|e| e.to_string())
    }
}
impl App {
    pub(crate) fn load_workspace(&mut self) {
        match Prefs::local() {
            Ok(mut prefs) => {
                if let Err(e) = prefs.portable_read() {
                    self.notice = Some(format!("Could not load portable settings. {e}"))
                }
                self.prefs = prefs;
            }
            Err(e) => {
                self.prefs.failed = true;
                self.dialog = Some(Dialog::Error(format!(
                    "Cannot verify app protection. Uninstalling is locked until local settings can be read. {e}"
                )));
            }
        }
        if let Err(e) = self.flow.load() {
            self.flow.read_error = true;
            self.notice = Some(format!("Could not read pending scans. {e}"));
        }
        if let Err(e) = self.flow.load_queue() {
            self.notice = Some(e);
        }
        if let Err(e) = self.flow.load_results() {
            self.notice = Some(e);
        }
        self.extras.update_due = self.prefs.updates;
    }
    pub(crate) fn save_prefs(&mut self, previous: Prefs) {
        if let Err(e) = self.prefs.local_save(&previous) {
            self.prefs = previous;
            self.dialog = Some(Dialog::Error(e))
        } else if self.prefs.portable
            && (self.prefs.theme != previous.theme || self.prefs.language != previous.language)
            && let Err(e) = self.prefs.portable_save()
        {
            self.dialog = Some(Dialog::Error(format!(
                "Appearance was saved locally only. {e}"
            )));
        }
    }
    pub(crate) fn toggle_lock(&mut self, id: &str) {
        if id.is_empty() || cfg!(feature = "preview") {
            return;
        }
        let previous = self.prefs.clone();
        let key = id.to_lowercase();
        if !self.prefs.locked.remove(&key) {
            if self.prefs.locked.len() >= MAX_LOCKS {
                self.dialog = Some(Dialog::Error(
                    "Unlock an app before protecting another.".into(),
                ));
                return;
            }
            self.prefs.locked.insert(key);
        }
        self.save_prefs(previous);
        // A failed save restores the old preferences. Keep the original queue
        // in that case, and use the same Unicode comparison as protected_id.
        if !self.prefs.failed && self.prefs.protected_id(id) {
            self.flow.selected.retain(|p| !self.prefs.protected(p));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(feature = "preview"))]
    #[test]
    fn protection_limit_never_writes_a_lock_list_too_long_to_reload() {
        let mut app = App::new(&egui::Context::default());
        app.task = None;
        app.prefs.locked = (0..MAX_LOCKS).map(|i| format!("item-{i}")).collect();
        app.toggle_lock("another");
        assert_eq!(app.prefs.locked.len(), MAX_LOCKS);
        assert!(matches!(app.dialog, Some(Dialog::Error(_))));
        assert!(!app.prefs.protected_id("another"));
    }
    #[test]
    fn a_portable_copy_cannot_override_local_locks_or_network_choice() {
        let p = Prefs::default();
        let a = Appearance {
            theme: p.theme,
            language: p.language,
        };
        let mut j = serde_json::to_value(&a).unwrap();
        j["updates"] = true.into();
        assert!(serde_json::from_value::<Appearance>(j).is_err());
    }
    #[test]
    fn protection_matches_registration_not_display_name() {
        let mut prefs = Prefs::default();
        prefs.locked.insert("hkcu\\alpha".into());
        let app = Program {
            id: "HKCU\\Alpha".into(),
            name: "Alpha".into(),
            ..Default::default()
        };
        assert!(prefs.protected(&app));
        assert!(!prefs.protected_id("HKLM\\Alpha"));
        prefs.failed = true;
        assert!(prefs.protected_id("other"));
    }
}
