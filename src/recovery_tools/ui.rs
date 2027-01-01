use super::*;
use crate::{
    App, Dialog, Page,
    model::{Job, human_bytes, reported},
    style::*,
};
use egui::{
    Align2, CollapsingHeader, Color32, Context, Label, Margin, RichText, ScrollArea, Ui, vec2,
};
use std::collections::BTreeMap;

mod dashboard;
mod files;
pub(super) use files::FilePicker;

fn reminder(ui: &mut Ui, items: &Recovery, days: u32) {
    let (count, bytes) = older(items, days, now());
    if count > 0 {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{}  ·  {count}  ·  {}",
                    tr("Older backups"),
                    human_bytes(bytes)
                ))
                .font(bold(14.))
                .color(accent()),
            );
            note(
                ui,
                format!(
                    "{days} {}.  {}",
                    tr("days or more"),
                    tr("Nothing expires automatically.")
                ),
            );
        });
    }
}

impl Entry {
    fn detail(&self, content_checked: bool) -> String {
        let info = match self {
            Self::Folder(b) => format!(
                "{}   ·   {}",
                human_bytes(b.bytes),
                integrity_label(b, content_checked)
            ),
            Self::Key(b) => tr(&b.item.summary()),
        };
        let elapsed = now().saturating_sub(self.created());
        let age = match elapsed {
            0..60 => tr("just now"),
            60..3600 => tr(&format!("{} min ago", elapsed / 60)),
            3600..86400 => tr(&format!("{} h ago", elapsed / 3600)),
            _ => tr(&format!("{} d ago", elapsed / 86400)),
        };
        format!("{info}    ·    {age}")
    }
}

pub(crate) fn integrity_label(backup: &cleanup::Backup, content_checked: bool) -> String {
    if !backup.has_checksum() {
        format!("{}  ·  {}", tr("Legacy backup"), tr("No saved checksum"))
    } else if content_checked {
        tr("SHA-256 verified")
    } else {
        tr("Metadata checked")
    }
}

impl Tools {
    pub(crate) fn backup_filters(&mut self, ui: &mut Ui, visible: &mut Visible<'_>) {
        let folders = visible.folders.len();
        let keys = visible.registry.len();
        ui.horizontal_wrapped(|ui| {
            for (kind, label, count) in [
                (BackupKind::All, "All backups", folders + keys),
                (BackupKind::Folders, "Folders", folders),
                (BackupKind::Registry, "Registry", keys),
            ] {
                ui.selectable_value(&mut self.kind, kind, format!("{} ({count})", tr(label)));
            }
        });
        visible.restrict(self.kind);
    }

    pub(crate) fn preview(&self, ui: &mut Ui, entry: &cleanup::Finding) {
        self.file_list(ui, &entry.preview, &entry.path, false)
    }

    fn file_list(&self, ui: &mut Ui, preview: &Preview, path: &Path, restoring: bool) {
        let title = format!("{}  ·  {}", tr("File preview"), preview.total);
        CollapsingHeader::new(RichText::new(title).color(accent()).font(bold(14.)))
            .id_salt(("preview", path, restoring))
            .default_open(restoring)
            .show(ui, |ui| {
                if preview.entries.is_empty() {
                    note(ui, "Empty folder");
                    return;
                }
                note(
                    ui,
                    if restoring {
                        "Names and sizes only. Restoring moves the entire folder out of quarantine."
                    } else {
                        "Names and sizes only. Check for personal data before moving this folder."
                    },
                );
                if preview.total > preview.entries.len() {
                    note(ui, "Showing a limited sample.");
                }
                let mut rows: Vec<_> = preview.entries.iter().collect();
                rows.sort_by_key(|e| e.hint.unwrap_or(HINTS.len()));
                for row in rows {
                    ui.horizontal_wrapped(|ui| {
                        if let Some(kind) = row.hint {
                            ui.label(
                                RichText::new(tr(HINTS[kind]))
                                    .font(bold(13.))
                                    .color(accent())
                                    .background_color(pale()),
                            );
                        }
                        if let Some(bytes) = row.size {
                            note(ui, human_bytes(bytes))
                        } else {
                            note(ui, "Folder")
                        }
                        ui.add(
                            Label::new(RichText::new(&row.relative).color(ink()))
                                .wrap()
                                .selectable(true),
                        );
                    });
                }
            });
    }

    fn report(&mut self, ui: &mut Ui) {
        let Some(report) = self.summary.as_mut() else {
            return;
        };
        let complete = report.failures.is_empty() && !report.log_failed;
        let dismiss = card()
            .fill(if complete { surface() } else { warning_fill() })
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let close = ui
                    .horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("{}  ·  {}", tr("Restored"), report.successes))
                                .color(green())
                                .font(bold(15.)),
                        );
                        if !report.failures.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "{}  ·  {}",
                                    tr("Failed"),
                                    report.failures.len()
                                ))
                                .color(danger())
                                .font(bold(15.)),
                            );
                        }
                        ui.small_button(tr("Dismiss")).clicked()
                    })
                    .inner;
                if report.log_failed {
                    note(ui, "Some actions could not be saved to History.")
                }
                if let Some(path) = &report.alternate {
                    ui.add(
                        Label::new(path.display().to_string())
                            .wrap()
                            .selectable(true),
                    );
                    if button(ui, "Open restored folder", false).clicked() {
                        report.open_error = cleanup::show_storage_folder(path).err();
                    }
                    if let Some(error) = &report.open_error {
                        note(ui, error);
                    }
                }
                for path in &report.restored_folders {
                    ui.add(
                        Label::new(path.display().to_string())
                            .wrap()
                            .selectable(true),
                    );
                    if ui
                        .push_id(path, |ui| button(ui, "Open restored folder", false))
                        .inner
                        .clicked()
                    {
                        report.open_error = cleanup::show_storage_folder(path).err();
                    }
                }
                if report.alternate.is_none()
                    && let Some(error) = &report.open_error
                {
                    note(ui, error);
                }
                for failure in &report.failures {
                    ui.add(
                        Label::new(RichText::new(failure).color(danger()))
                            .wrap()
                            .selectable(true),
                    );
                }
                close
            })
            .inner;
        if dismiss {
            self.summary = None;
        }
    }

    fn request_review(&mut self, entries: &[Entry]) {
        self.checked = None;
        self.review = Some(entries.to_vec());
        self.requested = true;
    }

    fn sessions(&mut self, ui: &mut Ui, visible: &Visible<'_>) {
        if visible.filtered {
            return;
        }
        let mut groups = BTreeMap::<(u64, String), Vec<Entry>>::new();
        let entries = visible
            .folders
            .iter()
            .copied()
            .filter(|b| b.session.is_some())
            .cloned()
            .map(Entry::Folder)
            .chain(
                visible
                    .registry
                    .iter()
                    .copied()
                    .filter(|b| b.session.is_some())
                    .cloned()
                    .map(Entry::Key),
            );
        for e in entries {
            if let Some(id) = e.session() {
                groups
                    .entry((id, e.app().to_lowercase()))
                    .or_default()
                    .push(e);
            }
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by_key(|((session, _), entries)| {
            std::cmp::Reverse((entries.iter().map(Entry::created).max(), *session))
        });
        let Some((_, last)) = groups.first() else {
            return;
        };
        let caption = |entries: &[Entry]| {
            format!(
                "{}  ·  {}  ·  {}",
                entries[0].app(),
                crate::guide::utc(entries.iter().map(Entry::created).max().unwrap_or_default()),
                entries.len()
            )
        };
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(valid_set(last), |ui| button(ui, "Undo last cleanup", false))
                .inner
                .clicked()
            {
                self.request_review(last);
            }
            note(ui, caption(last));
        });
        note(
            ui,
            "Only available backups can be restored. This cannot reinstall apps or recover permanently deleted data.",
        );
        CollapsingHeader::new(
            RichText::new(tr("Cleanup sessions"))
                .font(bold(16.))
                .color(accent()),
        )
        .id_salt("restore sessions")
        .show(ui, |ui| {
            note(ui, "Older backups without a session are listed separately.");
            for (key, entries) in &groups {
                ui.push_id(key, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled_ui(valid_set(entries), |ui| {
                                button(ui, "Review session", false)
                            })
                            .inner
                            .clicked()
                        {
                            self.request_review(entries);
                        }
                        note(ui, caption(entries));
                    });
                    if !valid_set(entries) {
                        note(ui, "Choose separate backups under Restore by app.");
                    }
                });
            }
        });
    }

    pub(crate) fn groups(
        &mut self,
        ui: &mut Ui,
        items: &Recovery,
        visible: &Visible<'_>,
        days: u32,
    ) {
        self.report(ui);
        reminder(ui, items, days);
        self.sessions(ui, visible);
        self.selection.retain(|s| visible.contains(s));
        if items.folders.len() + items.registry.len() < 2 {
            self.selection.clear();
            return;
        }
        if visible.folders.is_empty() && visible.registry.is_empty() {
            return;
        }
        CollapsingHeader::new(RichText::new(tr("Restore by app")).font(bold(16.)).color(accent()))
            .id_salt("grouped recovery")
            .show(ui,|ui|{
                note(ui,"Select one backup per destination. Existing files and registry keys are never overwritten.");
                if visible.filtered || !self.selection.is_empty() {
                    note(ui, "Changing filters clears hidden selections.");
                }
                let entries=visible.folders.iter().copied().cloned().map(Entry::Folder)
                    .chain(visible.registry.iter().copied().cloned().map(Entry::Key));
                let mut groups=BTreeMap::<String,Vec<Entry>>::new();
                for entry in entries {groups.entry(entry.app().to_lowercase()).or_default().push(entry);}
                let destinations: Vec<_> = self.selection.iter().map(Entry::destination_key).collect();
                for (name,mut group) in groups {
                    group.sort_by_key(|e|std::cmp::Reverse(e.created()));
                    let title=format!("{}  ·  {}",group[0].app(),group.len());
                    let selected=self.selection.first().is_none_or(|e|e.app().to_lowercase()==name);
                    CollapsingHeader::new(RichText::new(title).font(bold(15.)).color(ink()))
                        .id_salt(("restore group",name))
                        .default_open(visible.folders.len()+visible.registry.len()<=4)
                        .show(ui,|ui| {
                            for entry in group {
                                self.group_row(ui, entry, selected, &destinations, items.content_checked);
                            }
                        });
                }
                if self.selection.is_empty(){return}
                let valid=valid_set(&self.selection);
                if !valid {note(ui,"Choose distinct destinations. Restore a folder and its caches separately.")}
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled_ui(valid,|ui|button(ui,"Review selection",true)).inner.clicked(){
                        self.request_review(&self.selection.clone());
                    }
                    if button(ui,"Clear selection",false).clicked(){self.selection.clear();}
                    if let Some(first)=self.selection.first(){note(ui,format!("{}   ·   {} / {MAX_ITEMS}",first.app(),self.selection.len()))}
                });
            });
    }

    fn group_row(
        &mut self,
        ui: &mut Ui,
        entry: Entry,
        same_app: bool,
        destinations: &[PathBuf],
        content_checked: bool,
    ) {
        let mut checked = self.selection.contains(&entry);
        let conflict = same_app && !checked && overlaps(destinations, &entry.destination_key());
        let enabled = same_app && !conflict && (checked || self.selection.len() < MAX_ITEMS);
        let id = match &entry {
            Entry::Folder(b) => ("folder", &b.id),
            Entry::Key(b) => ("key", &b.id),
        };
        let response = ui
            .push_id(id, |ui| {
                ui.add_enabled(
                    enabled,
                    egui::Checkbox::new(&mut checked, entry.destination()),
                )
            })
            .inner;
        note(ui, entry.detail(content_checked));
        if conflict {
            note(ui, "This destination overlaps a selected backup.");
        }
        if response.changed() {
            if checked {
                self.selection.push(entry);
            } else {
                self.selection.retain(|s| s != &entry);
            }
        }
    }
}

impl App {
    pub(crate) fn confirm_restore(
        &mut self,
        ui: &mut Ui,
        backup: &cleanup::Backup,
        limit: f32,
    ) -> bool {
        heading(ui, "Restore this folder?", 22.);
        let preview = self
            .recovery_tools
            .restore
            .as_deref()
            .filter(|p| p.backup == *backup);
        let ready = preview.is_some();
        let aside = preview.is_some_and(|p| p.conflict.is_some());
        ScrollArea::vertical()
            .max_height(limit)
            .id_salt(("restore", &backup.id))
            .show(ui, |ui| {
                raw_heading(ui, &backup.app, 16.);
                note(ui, format!("{}   ·   {}", human_bytes(backup.bytes), integrity_label(backup, preview.is_some())));
                note(ui, "Original location");
                ui.add(Label::new(backup.original.display().to_string()).wrap().selectable(true));
                let Some(preview) = preview else {
                    note(ui, "Preview unavailable. Review the folder again.");
                    return;
                };
                if let Some(reason) = &preview.conflict {
                    card().fill(warning_fill()).inner_margin(10).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        note(ui, "Original location unavailable.");
                        note(ui, reason);
                        note(ui, "Restore to a new folder without merging or overwriting files");
                        ui.add(Label::new(preview.destination.display().to_string()).wrap().selectable(true));
                    });
                } else {
                    note(ui, "Original location available. Restore will stop if another item appears there.");
                }
                self.recovery_tools.file_list(ui, &preview.files, &preview.destination, true);
            });
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Cancel", false).clicked() {
                self.recovery_tools.restore = None;
                return true;
            }
            let label = if aside {
                "Restore to new folder"
            } else {
                "Restore folder"
            };
            if ui
                .add_enabled_ui(ready, |ui| button(ui, label, true))
                .inner
                .clicked()
                && let Some(review) = self.recovery_tools.restore.take()
            {
                let job = if aside {
                    Job::RecoveryTool(Action::RestoreAside(
                        Box::new(review.backup),
                        review.destination,
                    ))
                } else {
                    Job::Restore(review.backup)
                };
                self.start(ui.ctx(), job);
                return true;
            }
            false
        })
        .inner
    }

    pub(crate) fn backup_integrity(ui: &mut Ui, items: &Recovery) -> bool {
        ui.horizontal_wrapped(|ui| {
            let clicked = ui.add_enabled_ui(!cfg!(feature = "preview"), |ui| {
                button(ui, "Verify backups", false).clicked()
            }).inner;
            if items.content_checked {
                let hashed = items.folders.iter().filter(|b| b.has_checksum()).count();
                for (label, count, color) in [
                    ("SHA-256 verified", hashed, green()),
                    ("Registry backups verified", items.registry.len(), green()),
                    ("No saved checksum", items.folders.len() - hashed, muted()),
                    ("Warnings", items.warnings.len(), danger()),
                ] {
                    if count > 0 {
                        ui.label(RichText::new(format!("{}  ·  {count}", tr(label))).font(bold(14.)).color(color));
                    }
                }
                if items.warnings.is_empty() && items.registry.is_empty() && items.folders.is_empty() {
                    note(ui, "No backups found.");
                }
            } else {
                note(ui, "Check all saved folder checksums and encrypted registry backups without restoring anything.");
            }
            clicked
        }).inner
    }

    pub(crate) fn dispatch_recovery_tool(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.recovery_tools.requested)
            && self.task.is_none()
            && self.dialog.is_none()
            && self.page == Page::Recovery
        {
            self.dialog = Some(Dialog::RestoreGroup);
            ctx.request_repaint();
        }
    }

    pub(crate) fn confirm_group(&mut self, ui: &mut Ui) -> bool {
        let Some(entries) = &self.recovery_tools.review else {
            return true;
        };
        let mut visible = Visible::new(&self.recovery_items, &self.recovery_query, false);
        visible.restrict(self.recovery_tools.kind);
        if !valid_set(entries)
            || !entries.iter().all(|e| visible.contains(e))
            || self
                .recovery_tools
                .checked
                .as_ref()
                .is_some_and(|rows| !rows.iter().map(|r| &r.entry).eq(entries.iter()))
        {
            note(ui, "Invalid recovery selection. Review the backups again.");
            if button(ui, "Cancel", false).clicked() {
                self.recovery_tools.review = None;
                self.recovery_tools.checked = None;
                return true;
            }
            return false;
        }
        let inspected = self.recovery_tools.checked.is_some();
        heading(
            ui,
            if inspected {
                "Restore selected items?"
            } else {
                "Review selection"
            },
            22.,
        );
        raw_heading(
            ui,
            format!("{}   ·   {}", entries[0].app(), entries.len()),
            17.,
        );
        if inspected {
            note(
                ui,
                "Unchecked items will be skipped. All selected backups and destinations are checked again before restoring.",
            );
            note(
                ui,
                "Some items may fail independently. Successful restores are kept.",
            );
        } else {
            note(
                ui,
                "Check every backup and destination before choosing what to restore. This check makes no changes.",
            );
        }
        let limit = (ui.ctx().screen_rect().height() - 335.).clamp(96., 360.);
        ScrollArea::vertical()
            .max_height(limit)
            .id_salt(("restore selection", inspected))
            .show(ui, |ui| {
                if let Some(rows) = self.recovery_tools.checked.as_mut() {
                    for (i, row) in rows.iter_mut().enumerate() {
                        ui.push_id(i, |ui| {
                            ui.add(Label::new(row.entry.destination()).wrap().selectable(true));
                            match &row.target {
                                Err(reason) => {
                                    ui.colored_label(danger(), tr("Unavailable"));
                                    note(ui, reason);
                                }
                                Ok(target) => {
                                    note(ui, row.entry.detail(true));
                                    match target {
                                        Destination::Original => {
                                            ui.checkbox(
                                                &mut row.selected,
                                                tr("Restore to original location"),
                                            );
                                        }
                                        Destination::Alternative { path, reason } => {
                                            ui.colored_label(
                                                danger(),
                                                tr("Original location unavailable."),
                                            );
                                            note(ui, reason);
                                            ui.add(
                                                Label::new(path.display().to_string())
                                                    .wrap()
                                                    .selectable(true),
                                            );
                                            ui.checkbox(
                                                &mut row.selected,
                                                tr("Restore to new folder"),
                                            );
                                        }
                                    }
                                }
                            }
                            ui.separator();
                        });
                    }
                } else {
                    for entry in entries {
                        ui.add(Label::new(entry.destination()).wrap().selectable(true));
                        note(ui, entry.detail(self.recovery_items.content_checked));
                    }
                }
            });
        let count = self.recovery_tools.checked.as_ref().map_or(0, |rows| {
            rows.iter()
                .filter(|r| r.selected && r.target.is_ok())
                .count()
        });
        let total = entries.len();
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Cancel", false).clicked() {
                self.recovery_tools.review = None;
                self.recovery_tools.checked = None;
                return true;
            }
            if !inspected {
                if button(ui, "Check backups", true).clicked()
                    && let Some(selection) = self.recovery_tools.review.take()
                {
                    self.start(ui.ctx(), Job::RecoveryTool(Action::Inspect(selection)));
                    return true;
                }
                return false;
            }
            note(ui, format!("{}  ·  {count} / {total}", tr("Selected")));
            if ui
                .add_enabled_ui(count > 0, |ui| button(ui, "Restore selected", true))
                .inner
                .clicked()
                && let Some(rows) = self.recovery_tools.checked.take()
            {
                self.recovery_tools.review = None;
                let selected = rows
                    .into_iter()
                    .filter(|row| row.selected && row.target.is_ok())
                    .collect();
                self.start(ui.ctx(), Job::RecoveryTool(Action::Restore(selected)));
                return true;
            }
            false
        })
        .inner
    }

    pub(crate) fn recovery_result(&mut self, ctx: &Context, outcome: Outcome) {
        match outcome {
            Outcome::Dashboard(disk, apps, warnings) => {
                self.set_apps(ctx, apps);
                self.catalog.warnings = warnings;
                self.recovery_tools.disk = Some(disk);
            }
            Outcome::DashboardFailed(error) => {
                self.recovery_tools.disk = None;
                self.catalog.warnings = vec![error.clone()];
                self.dialog = Some(Dialog::Error(error));
            }
            Outcome::Verified(items) => self.recovery_items = *items,
            Outcome::Inspected(rows) => {
                self.recovery_tools.review = Some(rows.iter().map(|r| r.entry.clone()).collect());
                self.recovery_tools.checked = Some(rows);
                self.dialog = Some(Dialog::RestoreGroup);
            }
            Outcome::FileList(Ok(files)) => {
                self.recovery_tools.picker = Some(Box::new(FilePicker::new(files)));
                self.dialog = Some(Dialog::RecoverFile);
            }
            Outcome::FileList(Err(error)) => {
                self.recovery_tools.clear_picker();
                self.dialog = Some(Dialog::Error(error));
            }
            Outcome::Previewed(Ok(preview)) => {
                self.dialog = Some(Dialog::Restore(preview.backup.clone()));
                self.recovery_tools.restore = Some(preview);
            }
            Outcome::Previewed(Err(error)) => {
                self.recovery_tools.restore = None;
                self.dialog = Some(Dialog::Error(error));
            }
            Outcome::Restored(summary) => {
                self.recovery_tools.summary = Some(summary);
                self.recovery_tools.selection.clear();
                self.scan_stale = self.scan.is_some();
                self.page = Page::Recovery;
                self.start(ctx, Job::Recovery);
            }
        }
    }
}
