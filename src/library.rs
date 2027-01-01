//! Optional, Windows-account-local organization. Never part of cleanup policy.
use crate::{history, inventory::Program, model::Catalog, style::*};
use egui::{Key, Modifiers, Ui};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::mpsc,
    time::Duration,
};

const STORE: &str = "library.dat";
#[derive(Serialize, Deserialize, Default, PartialEq, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
struct Data {
    favorites: BTreeSet<String>,
    groups: BTreeMap<String, BTreeSet<String>>,
    zoom: u16,
}

#[derive(Default)]
pub(crate) struct Library {
    data: Data,
    draft: String,
    error: Option<String>,
    history: Option<mpsc::Receiver<Result<Vec<history::Event>, String>>>,
    events: Option<Result<Vec<history::Event>, String>>,
}
fn identity(p: &Program) -> String {
    format!(
        "{}\0{}\0{}",
        p.id.to_lowercase(),
        p.name.to_lowercase(),
        p.publisher.to_lowercase()
    )
}
fn parse(bytes: Option<Vec<u8>>) -> io::Result<Data> {
    let Some(bytes) = bytes else {
        return Ok(Data::default());
    };
    let d: Data = serde_json::from_slice(&bytes)?;
    if d.groups.len() > 64
        || d.groups.keys().any(|g| {
            g.trim().is_empty() || g.chars().count() > 40 || g.chars().any(char::is_control)
        })
    {
        return Err(io::Error::other("Invalid app groups."));
    }
    Ok(d)
}
impl Library {
    pub(crate) fn load(&mut self) {
        match history::read_local(STORE).and_then(parse) {
            Ok(data) => self.data = data,
            Err(e) => self.error = Some(e.to_string()),
        }
    }
    fn update(&mut self, f: impl FnOnce(&mut Data)) {
        let mut next = self.data.clone();
        f(&mut next);
        if !cfg!(any(test, feature = "preview"))
            && let Err(e) = history::update_local(STORE, |raw| {
                if parse(raw)? != self.data {
                    return Err(io::Error::other(
                        "Groups changed in another window. Reopen Unlatch.",
                    ));
                }
                Ok(serde_json::to_vec(&next)?)
            })
        {
            self.error = Some(e.to_string());
            return;
        }
        self.error = None;
        self.data = next;
    }
    pub(crate) fn scale(&self) -> u16 {
        match self.data.zoom {
            85 | 90 | 100 | 110 | 125 | 150 => self.data.zoom,
            _ => 100,
        }
    }
    pub(crate) fn controls(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Interface scale"));
            for zoom in [85, 90, 100, 110, 125, 150] {
                if ui
                    .selectable_label(self.scale() == zoom, format!("{zoom}%"))
                    .clicked()
                {
                    self.update(|d| d.zoom = zoom);
                    ui.ctx().request_repaint();
                }
            }
        });
        note(ui, "Scale adapts to the window size. Saved on this PC.");
        if let Some(e) = &self.error {
            ui.colored_label(danger(), tr(e));
        }
    }

    fn apply(&self, c: &mut Catalog) {
        c.members = match &c.group {
            None => None,
            Some(g) if g.is_empty() => Some(self.data.favorites.clone()),
            Some(g) => self.data.groups.get(g).cloned(),
        };
        if c.members.is_none() {
            c.group = None;
        }
        c.filter();
    }
    pub(crate) fn bar(&self, ui: &mut Ui, c: &mut Catalog) -> bool {
        let mut choice = c.group.clone();
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut choice, None, tr("All groups"));
            ui.selectable_value(&mut choice, Some(String::new()), tr("Favorites"))
                .on_hover_text("Ctrl+Shift+F");
            ui.menu_button(tr("My groups"), |ui| {
                if self.data.groups.is_empty() {
                    note(ui, "Open app details to create a group.");
                }
                egui::ScrollArea::vertical()
                    .max_height(226.)
                    .show(ui, |ui| {
                        for (g, ids) in &self.data.groups {
                            if ui
                                .selectable_value(
                                    &mut choice,
                                    Some(g.clone()),
                                    format!("{g}  ({})", ids.len()),
                                )
                                .clicked()
                            {
                                ui.close_menu();
                            }
                        }
                    });
            });
            if let Some(g) = &choice
                && !g.is_empty()
            {
                ui.colored_label(accent(), g);
            }
        });
        if choice == c.group {
            return false;
        }
        c.group = choice;
        self.apply(c);
        true
    }
    pub(crate) fn favorites(&self, c: &mut Catalog) {
        c.group = if c.group.as_deref() == Some("") {
            None
        } else {
            Some(String::new())
        };
        self.apply(c);
    }
    pub(crate) fn forget_history(&mut self) {
        self.history = None;
        self.events = None;
        self.draft.clear();
    }
    pub(crate) fn details(&mut self, ui: &mut Ui, c: &mut Catalog, app: &Program) {
        let id = identity(app);
        let mut favorite = self.data.favorites.contains(&id);
        let mut change = None;
        ui.horizontal_wrapped(|ui| {
            let clicked = ui
                .checkbox(&mut favorite, tr("Favorite"))
                .on_hover_text("Ctrl+D")
                .changed();
            let hotkey = ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::D));
            if hotkey || clicked {
                if !clicked {
                    favorite = !favorite;
                }
                self.update(|d| {
                    if favorite {
                        d.favorites.insert(id.clone());
                    } else {
                        d.favorites.remove(&id);
                    }
                });
                self.apply(c);
            }
            ui.menu_button(tr("My groups"), |ui| {
                ui.set_min_width(245.);
                egui::ScrollArea::vertical()
                    .max_height(182.)
                    .show(ui, |ui| {
                        for (g, items) in &self.data.groups {
                            let mut has = items.contains(&id);
                            if ui.checkbox(&mut has, g).changed() {
                                change = Some((g.clone(), has));
                            }
                        }
                    });
                let input = ui.add(
                    egui::TextEdit::singleline(&mut self.draft)
                        .hint_text(tr("New group"))
                        .char_limit(40),
                );
                let name = self.draft.trim();
                let ok = !name.is_empty()
                    && !name.chars().any(char::is_control)
                    && self.data.groups.len() < 64
                    && !self
                        .data
                        .groups
                        .keys()
                        .any(|g| g.to_lowercase() == name.to_lowercase());
                if ui
                    .add_enabled(ok, egui::Button::new(tr("Create and add")))
                    .clicked()
                    || (ok && input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                {
                    change = Some((name.to_owned(), true));
                    self.draft.clear();
                    ui.close_menu();
                }
            });
            for (g, ids) in &self.data.groups {
                if ids.contains(&id) {
                    ui.colored_label(accent(), g);
                }
            }
        });
        if let Some((g, add)) = change {
            self.update(|d| {
                if add {
                    d.groups.entry(g).or_default().insert(id);
                } else if let Some(set) = d.groups.get_mut(&g) {
                    set.remove(&id);
                    if set.is_empty() {
                        d.groups.remove(&g);
                    }
                }
            });
            self.apply(c);
        }
        if let Some(e) = &self.error {
            ui.colored_label(danger(), tr(e));
        }
        ui.collapsing(tr("Uninstall and cleanup history"), |ui| {
            if self.history.is_none() && self.events.is_none() {
                if cfg!(any(test, feature = "preview")) {
                    self.events = Some(Ok(Vec::new()));
                } else {
                    let (send, recv) = mpsc::channel();
                    self.history = Some(recv);
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let _ = send.send(history::load());
                        ctx.request_repaint();
                    });
                }
            }
            if let Some(rx) = &self.history {
                match rx.try_recv() {
                    Ok(result) => self.events = Some(result),
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.events = Some(Err("History unavailable.".into()))
                    }
                    Err(_) => {
                        ui.spinner();
                        ui.ctx().request_repaint_after(Duration::from_millis(120));
                        return;
                    }
                }
                self.history = None;
            }
            match &self.events {
                Some(Ok(events)) => {
                    let key = crate::cleanup::app_folder(&app.name).to_lowercase();
                    let mut count = 0;
                    for e in events
                        .iter()
                        .filter(|e| crate::cleanup::app_folder(&e.app).to_lowercase() == key)
                    {
                        count += 1;
                        ui.colored_label(
                            if e.success { green() } else { danger() },
                            format!("{}  ·  {}", crate::guide::utc(e.time), tr(&e.action)),
                        );
                        let detail = if e.action == "Start vendor uninstaller" {
                            tr(&e.detail)
                        } else {
                            e.detail.clone()
                        };
                        ui.add(egui::Label::new(detail).wrap().selectable(true));
                    }
                    if count == 0 {
                        note(ui, "No recorded actions for this name.");
                    } else {
                        note(ui, "Matched by app name. Earlier installs can appear here.");
                    }
                }
                Some(Err(e)) => {
                    ui.colored_label(danger(), tr(e));
                }
                None => (),
            }
        });
    }
}
pub(crate) fn includes(group: &BTreeSet<String>, app: &Program) -> bool {
    group.contains(&identity(app))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn favorite_filter_is_registration_specific_and_survives_a_version_update() {
        let mut c = Catalog::default();
        let mut l = Library::default();
        let a = Program {
            id: "HKCU\\desk".into(),
            name: "Desk".into(),
            ..Default::default()
        };
        c.apps = vec![
            a.clone(),
            Program {
                id: "HKLM\\desk".into(),
                ..a.clone()
            },
        ];
        l.update(|d| {
            d.favorites.insert(identity(&a));
        });
        c.apps[0].version = "1.1".into();
        l.favorites(&mut c);
        assert_eq!(c.rows, [0]);
        c.apps[0].publisher = "Different".into();
        c.filter();
        assert!(c.rows.is_empty());
        c.show_matches("Desk");
        assert_eq!(c.rows.len(), 2);
        assert_eq!(
            l.data,
            parse(Some(serde_json::to_vec(&l.data).unwrap())).unwrap()
        );
    }
}
