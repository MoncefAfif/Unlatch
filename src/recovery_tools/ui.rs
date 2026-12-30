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
    pub(crate) fn preview(&self, ui: &mut Ui, entry: &cleanup::Finding) {
        let preview = &entry.preview;
        let title = format!("{}  ·  {}", tr("File preview"), preview.total);
        CollapsingHeader::new(RichText::new(title).color(accent()).font(bold(14.)))
            .id_salt(("preview", &entry.path))
            .show(ui, |ui| {
                if preview.entries.is_empty() {
                    note(ui, "Empty folder");
                    return;
                }
                note(
                    ui,
                    "Names and sizes only. Check for personal data before moving this folder.",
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
        let Some(report) = self.summary.as_ref() else {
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

    pub(crate) fn groups(
        &mut self,
        ui: &mut Ui,
        items: &Recovery,
        visible: &Visible<'_>,
        days: u32,
    ) {
        self.report(ui);
        reminder(ui, items, days);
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
                    note(ui, "Changing the search clears hidden selections.");
                }
                let entries=visible.folders.iter().copied().cloned().map(Entry::Folder)
                    .chain(visible.registry.iter().copied().cloned().map(Entry::Key));
                let mut groups=BTreeMap::<String,Vec<Entry>>::new();
                for entry in entries {groups.entry(entry.app().to_lowercase()).or_default().push(entry);}
                for (name,mut group) in groups {
                    group.sort_by_key(|e|std::cmp::Reverse(e.created()));
                    let title=format!("{}  ·  {}",group[0].app(),group.len());
                    let selected=self.selection.first().is_none_or(|e|e.app().to_lowercase()==name);
                    CollapsingHeader::new(RichText::new(title).font(bold(15.)).color(ink()))
                        .id_salt(("restore group",name))
                        .default_open(visible.folders.len()+visible.registry.len()<=4)
                        .show(ui,|ui| {
                            for entry in group {
                                let mut checked=self.selection.contains(&entry);
                                let enabled=selected&&(checked||self.selection.len()<MAX_ITEMS);
                                let response=ui.add_enabled(enabled,egui::Checkbox::new(&mut checked,entry.destination()));
                                if response.changed() {
                                    if checked{self.selection.push(entry.clone())}else{self.selection.retain(|s|s!=&entry)}
                                }
                                note(ui,entry.detail(items.content_checked));
                            }
                        });
                }
                if self.selection.is_empty(){return}
                let valid=valid_set(&self.selection);
                if !valid {note(ui,"Choose distinct destinations. Restore a folder and its caches separately.")}
                ui.horizontal_wrapped(|ui|{
                    if ui.add_enabled_ui(valid,|ui|button(ui,"Review selection",true)).inner.clicked(){
                        self.review=Some(self.selection.clone());
                        self.requested=true;
                    }
                    if button(ui,"Clear selection",false).clicked(){self.selection.clear();}
                    if let Some(first)=self.selection.first(){note(ui,format!("{}   ·   {} / {MAX_ITEMS}",first.app(),self.selection.len()))}
                });
            });
    }
}

impl App {
    pub(crate) fn backup_integrity(&mut self, ui: &mut Ui) {
        let items = &self.recovery_items;
        let verify = ui.horizontal_wrapped(|ui| {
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
        }).inner;
        if verify {
            self.start(ui.ctx(), Job::RecoveryTool(Action::Verify));
        }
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
        let visible = Visible::new(&self.recovery_items, &self.recovery_query, false);
        if !valid_set(entries) || !entries.iter().all(|e| visible.contains(e)) {
            note(ui, "Invalid recovery selection. Review the backups again.");
            return button(ui, "Cancel", false).clicked();
        }
        heading(ui, "Restore selected items?", 22.);
        raw_heading(
            ui,
            format!("{}   ·   {}", entries[0].app(), entries.len()),
            17.,
        );
        note(
            ui,
            "Some items may fail independently. Successful restores are kept.",
        );
        let limit = (ui.ctx().screen_rect().height() - 275.).clamp(120., 390.);
        ScrollArea::vertical()
            .max_height(limit)
            .id_salt("restore selection")
            .show(ui, |ui| {
                for entry in entries {
                    ui.add(Label::new(entry.destination()).wrap().selectable(true));
                    note(ui, entry.detail(self.recovery_items.content_checked));
                }
            });
        ui.add_space(8.);
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Cancel", false).clicked() {
                self.recovery_tools.review = None;
                return true;
            }
            if button(ui, "Restore selected", true).clicked()
                && let Some(entries) = self.recovery_tools.review.take()
            {
                self.start(ui.ctx(), Job::RecoveryTool(Action::Restore(entries)));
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
