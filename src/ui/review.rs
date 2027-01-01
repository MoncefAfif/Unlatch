use super::*;
use crate::cleanup::FolderMode;

fn age(created: u64) -> String {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .saturating_sub(created);
    match elapsed {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", elapsed / 60),
        3600..86400 => format!("{} h ago", elapsed / 3600),
        _ => format!("{} d ago", elapsed / 86400),
    }
}

fn danger_button(ui: &mut Ui, title: &str, solid: bool) -> Response {
    let label = RichText::new(format!("  {}  ", tr(title)))
        .font(bold(14.))
        .color(if solid { WHITE } else { danger() });
    ui.add(
        Button::new(label)
            .min_size(vec2(60., 36.))
            .corner_radius(7)
            .fill(if solid { danger_fill() } else { surface() })
            .stroke((1., if solid { danger_fill() } else { edge() })),
    )
}

impl App {
    pub(crate) fn scan_target(&mut self) -> Option<Program> {
        if let Some(report) = &self.scan {
            return Some(report.app.clone());
        }
        let name = self.target.trim();
        let lower = name.to_lowercase();
        let mut matches: Vec<_> = self
            .catalog
            .apps
            .iter()
            .filter(|app| app.name.to_lowercase() == lower)
            .cloned()
            .collect();
        if matches.len() > 1 {
            self.dialog = Some(Dialog::ChooseScan(matches));
            return None;
        }
        Some(matches.pop().unwrap_or_else(|| Program {
            name: name.to_owned(),
            ..Default::default()
        }))
    }

    pub(super) fn leftovers(&mut self, ui: &mut Ui, focus: bool) {
        self.batch_results_button(ui);
        let bar = row_rect(ui, 42.);
        let edit = search_input(
            ui,
            inset(bar, 0., bar.width() - 130.),
            &mut self.target,
            "Exact app name, e.g. Example Editor",
            focus,
        );
        if edit.changed() {
            self.scan = None;
            self.scan_stale = false;
            self.folder_mode = FolderMode::KeepData;
            self.selected.clear();
            self.notice = None;
        }
        let scan = inset(bar, bar.width() - 118., 118.);
        let enabled = !self.target.trim().is_empty();
        let response = press(ui, scan, "scan");
        ui.painter()
            .rect_filled(scan, 8, if enabled { primary_fill() } else { edge() });
        ui.painter().text(
            scan.center(),
            Align2::CENTER_CENTER,
            if self.scan.is_some() {
                tr("Scan again")
            } else {
                tr("Scan")
            },
            bold(14.),
            if enabled { WHITE } else { muted() },
        );
        // A single-line TextEdit releases its focus when Enter submits it.
        let submitted = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        if enabled
            && self.task.is_none()
            && self.dialog.is_none()
            && (response.clicked() || submitted)
        {
            self.refresh(ui.ctx());
        }
        ui.add_space(12.);
        ScrollArea::vertical()
            .id_salt("scan results")
            .show(ui, |ui| self.scan_results(ui));
    }
    fn scan_results(&mut self, ui: &mut Ui) {
        if self.scan_stale {
            note(
                ui,
                "Results have changed. Scan again to review current locations.",
            );
            return;
        }
        let width = ui.available_width();
        if self.scan.is_some() {
            self.summary_actions(ui);
            ui.add_space(6.);
        }
        let mut protect = None;
        let Some(report) = &self.scan else {
            card().show(ui, |ui| {
                ui.set_width(width - 42.);
                heading(ui, "Find folders after an uninstall", 19.);
                note(
                    ui,
                    concat!(
                        "Enter the name shown in Windows. Unlatch checks Local and Roaming ",
                        "AppData and looks for registry keys with the same name."
                    ),
                );
                ui.add_space(6.);
                note(
                    ui,
                    concat!(
                        "Scan without making changes. Review each match before moving folders ",
                        "or removing a key. Unlatch verifies a registry backup before removal."
                    ),
                );
            });
            return;
        };
        if self.flow.pending.iter().any(|p| p.matches(&report.app)) {
            crate::workflow::timeline(ui, 2);
        }
        if let Some(reason) = &report.blocked {
            card()
                .inner_margin(Margin::symmetric(16, 10))
                .fill(warning_fill())
                .show(ui, |ui| {
                    ui.set_width(width - 34.);
                    heading(ui, "Review only", 16.);
                    note(ui, reason);
                });
        }
        if !report.warnings.is_empty() {
            card()
                .inner_margin(Margin::symmetric(16, 10))
                .fill(warning_fill())
                .show(ui, |ui| {
                    ui.set_width(width - 34.);
                    heading(ui, "Skipped items and warnings", 16.);
                    for warning in &report.warnings {
                        ui.add(Label::new(tr(warning)).wrap().selectable(true));
                    }
                });
        }
        if report.blocked.is_some() && report.found.is_empty() && report.registry.is_empty() {
            return;
        }
        card()
            .inner_margin(Margin::symmetric(16, 10))
            .show(ui, |ui| {
                ui.set_width(width - 34.);
                let mut keep = self.folder_mode == FolderMode::KeepData;
                ui.horizontal_wrapped(|ui| {
                    heading(
                        ui,
                        format!("AppData folders  ·  {}", report.found.len()),
                        18.,
                    );
                    if !report.found.is_empty() && ui.checkbox(&mut keep, tr("Keep my data")).changed() {
                        self.folder_mode = if keep { FolderMode::KeepData } else { FolderMode::Whole };
                        self.selected.clear();
                    }
                });
                if report.found.is_empty() {
                    note(
                        ui,
                        concat!(
                            "No eligible matches. Unlatch skips links, unreadable folders and ",
                            "folders that appear to be shared or in use."
                        ),
                    );
                } else {
                    if keep {
                        note(ui, "Only direct caches without personal file hints can move. Check each path. Registry keys are reviewed separately.");
                    } else {
                        ui.colored_label(danger(), tr("Whole folders can include saves, profiles and settings. Check each path."));
                    }
                    let rows: Vec<_> = report.folder_rows(self.folder_mode).collect();
                    self.selected.resize(rows.len(), false);
                    for (i, &(entry, eligible)) in rows.iter().enumerate() {
                        ui.separator();
                        let protected = self.prefs.excludes_path(&entry.path)
                            || self.prefs.protected(&report.app);
                        if protected || !eligible || report.blocked.is_some() {
                            self.selected[i] = false;
                        }
                        ui.horizontal(|ui| {
                            ui.add_enabled(
                                !protected && eligible && report.blocked.is_none(),
                                Checkbox::without_text(&mut self.selected[i]),
                            );
                            ui.vertical(|ui| {
                                ui.set_max_width((ui.available_width() - 20.).max(50.));
                                ui.add(
                                    Label::new(
                                        RichText::new(entry.path.display().to_string())
                                            .font(bold(14.)),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                                note(
                                    ui,
                                    format!(
                                        "{}    ·    {}",
                                        tr(&entry.reason),
                                        human_bytes(entry.bytes)
                                    ),
                                );
                            });
                        });
                        ui.horizontal_wrapped(|ui| {
                            if protected {
                                note(ui, "Protected by your settings");
                            } else {
                                entry.preview.advice(keep && eligible && report.blocked.is_none() && report.warnings.is_empty()).show(ui);
                                if ui.small_button(tr("Always protect folder")).clicked() {
                                    protect = entry.path.to_str().map(str::to_owned);
                                }
                            }
                        });
                        self.recovery_tools.preview(ui, entry);
                    }
                    if !rows.iter().any(|(_, eligible)| *eligible) {
                        return;
                    }
                    let plan = report.folder_plan(self.folder_mode, &self.prefs, &self.selected);
                    let n = plan.selected.len();
                    ui.add_space(4.);
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(format!("{}  ·  {n} / {}  ·  {}", tr("Selected"), plan.eligible, human_bytes(plan.selected_bytes)));
                        note(ui, format!("{}  ·  {}", tr("Eligible size"), human_bytes(plan.eligible_bytes)));
                        if n > 0 && ui.small_button(tr("Clear selection")).clicked() {
                            self.selected.fill(false);
                        }
                    });
                    if plan.personal > 0 {
                        ui.colored_label(danger(), format!("{}  ·  {}", tr("Selected folders with personal file hints"),plan.personal));
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.add_enabled_ui(n > 0 && self.selected.iter().any(|v| *v), |ui| {
                            if button(ui, &format!("Move to recovery ({n})"), true).clicked() {
                                self.dialog = Some(Dialog::Move);
                            }
                        });
                        note(ui, "Moving folders into Recovery does not free disk space.");
                    });
                }
            });
        card()
            .inner_margin(Margin::symmetric(16, 10))
            .show(ui, |ui| {
                ui.set_width(width - 34.);
                heading(
                    ui,
                    format!("Registry keys  ·  {}", report.registry.len()),
                    18.,
                );
                if report.registry.is_empty() && report.warnings.is_empty() {
                    note(ui, "No matching top-level Software keys found.");
                }
                if !report.registry.is_empty() {
                    note(
                        ui,
                        concat!(
                            "A key can hold shared settings. Unlatch creates an encrypted ",
                            "backup before removing it."
                        ),
                    );
                    for key in &report.registry {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width((width - 270.).max(100.));
                                field(ui, "Registry path", &key.path());
                                note(ui, key.summary());
                                crate::advice::Advice::Inspect.show(ui);
                            });
                            let protected = self.prefs.excludes(&key.exclusion_key())
                                || self.prefs.protected(&report.app);
                            if protected {
                                note(ui, "Protected by your settings");
                            } else if ui.small_button(tr("Protect key")).clicked() {
                                protect = Some(key.exclusion_key());
                            }
                            ui.add_enabled_ui(!protected && report.blocked.is_none(), |ui| {
                                if button(ui, "Review key", false).clicked() {
                                    self.acknowledged = false;
                                    self.dialog = Some(Dialog::RemoveKey(key.clone()));
                                }
                            });
                        });
                    }
                }
            });
        if let Some(key) = protect {
            let before = self.prefs.clone();
            match self.prefs.protect_path(&key) {
                Ok(true) => self.save_prefs(before),
                Ok(false) => {}
                Err(e) => self.dialog = Some(Dialog::Error(e.into())),
            }
        }
    }

    pub(super) fn activity(&mut self, ui: &mut Ui, focus: bool) {
        let bar = row_rect(ui, 42.);
        let mut changed = search_input(
            ui,
            inset(bar, 0., bar.width() - 160.),
            &mut self.history_query,
            "Search history",
            focus,
        )
        .changed();
        let rect = inset(bar, bar.width() - 145., 145.);
        let mut actions = ui.new_child(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        actions.add_enabled_ui(!self.history.is_empty() || self.history_failed, |ui| {
            if danger_button(ui, "Clear history", false).clicked() {
                self.dialog = Some(Dialog::ClearHistory);
            }
        });
        ui.add_space(9.);
        note(
            ui,
            "The last 200 cleanup and recovery actions stay on this PC. Clearing history keeps your backups.",
        );
        ui.add_space(5.);
        if self.history_failed {
            ui.label(
                RichText::new(tr("Could not read history. Refresh to try again.")).color(danger()),
            );
            return;
        }
        let q = crate::guide::history_query(&self.history_query);
        let mut rows: Vec<_> = self
            .history
            .iter()
            .filter(|e| crate::guide::matches_history(e, &q))
            .collect();
        if !self.history.is_empty() {
            let ok = rows.iter().filter(|e| e.success).count();
            ui.horizontal_wrapped(|ui| {
                for (status, label, count) in [
                    (None, "All actions", rows.len()),
                    (Some(true), "Completed", ok),
                    (Some(false), "Failed", rows.len() - ok),
                ] {
                    changed |= ui
                        .selectable_value(
                            &mut self.history_status,
                            status,
                            format!("{} ({count})", tr(label)),
                        )
                        .changed();
                }
            });
            if changed {
                // A changed selection needs new permission to include hidden
                // rows or private details in the next report.
                self.history_all = false;
                self.history_private = false;
            }
            rows.retain(|event| self.history_status.is_none_or(|ok| event.success == ok));
            ui.horizontal_wrapped(|ui| {
                if !q.is_empty() || self.history_status.is_some() {
                    ui.checkbox(&mut self.history_all, tr("Include all history"));
                } else {
                    self.history_all = false;
                }
                ui.checkbox(
                    &mut self.history_private,
                    tr("Include names, paths and details"),
                );
                let (query, status, count) = if self.history_all {
                    ("", None, self.history.len())
                } else {
                    (q.as_str(), self.history_status, rows.len())
                };
                if ui
                    .add_enabled(count > 0, egui::Button::new(tr("Cleanup report")))
                    .clicked()
                {
                    self.dialog = Some(Dialog::Summary(crate::guide::Summary::history(
                        &self.history,
                        query,
                        status,
                        self.history_private,
                    )));
                    self.history_private = false;
                    self.history_all = false;
                }
                note(
                    ui,
                    format!("{}  ·  {count} / {}", tr("Report rows"), self.history.len()),
                );
            });
        }
        let mut scroll = ScrollArea::vertical().id_salt("local history");
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(ui,|ui|{
            let width=ui.available_width();
            for event in &rows {
                card().inner_margin(Margin::symmetric(18,14)).show(ui,|ui|{
                    ui.set_width(width-38.);
                    ui.horizontal_wrapped(|ui|{
                        raw_heading(ui,&event.app,16.);
                        note(ui,format!("·   {}",tr(&event.action)));
                        ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                            ui.label(RichText::new(tr(&age(event.time))).size(14.).color(muted()))
                                .on_hover_text(crate::guide::utc(event.time));
                            let (status,color)=if event.success {("Completed",green())} else {("Failed",danger())};
                            ui.label(RichText::new(tr(status)).font(bold(13.)).color(color));
                        });
                    });
                    ui.add(Label::new(RichText::new(&event.detail).color(muted())).wrap().selectable(true));
                });
            }
            if rows.is_empty() {
                card().show(ui,|ui|{
                    ui.set_width(width-42.);
                    if self.history.is_empty() {
                        heading(ui,"No cleanup activity yet",17.);
                        note(ui,"Folder moves, permanent deletions, registry removals and restores will appear here.");
                    } else { note(ui,"No actions match this search."); }
                });
            }
        });
    }

    pub(super) fn recovery(&mut self, ui: &mut Ui, focus: bool) {
        use crate::recovery_tools::{BackupKind, Visible};

        let bar = row_rect(ui, 42.);
        let previous = self.recovery_tools.kind;
        let mut changed = search_input(
            ui,
            if previous == BackupKind::Registry {
                bar
            } else {
                inset(bar, 0., bar.width() - 160.)
            },
            &mut self.recovery_query,
            "Search by app or path",
            focus,
        )
        .changed();
        if previous != BackupKind::Registry {
            let rect = inset(bar, bar.width() - 146., 146.);
            let r = press(ui, rect, "folder order").on_hover_text(tr("Toggle folder sort order"));
            outlined(ui.painter(), rect, r.hovered() || r.has_focus());
            ui.painter().text(
                rect.center() - vec2(9., 0.),
                Align2::CENTER_CENTER,
                if self.largest_first {
                    tr("Largest first")
                } else {
                    tr("Newest first")
                },
                bold(14.),
                ink(),
            );
            icon(
                ui.painter(),
                rect.right_center() - vec2(20., 0.),
                "\u{e8cb}",
                14.,
                accent(),
            );
            if r.clicked() {
                self.largest_first = !self.largest_first;
                changed = true;
            }
        }
        let items = &self.recovery_items;
        let mut visible = Visible::new(items, &self.recovery_query, self.largest_first);
        self.recovery_tools.backup_filters(ui, &mut visible);
        let kind = self.recovery_tools.kind;
        let mut scroll = ScrollArea::vertical().id_salt("recovery list");
        if changed || kind != previous {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let mut preview = None;
        scroll.show(ui, |ui| {
            let width = ui.available_width();
            if Self::backup_integrity(ui, items) {
                preview = Some(crate::recovery_tools::Action::Verify);
            }
            self.recovery_tools
                .groups(ui, items, &visible, self.prefs.reminder_days);
            let crate::recovery_tools::Visible {
                folders,
                registry,
                filtered,
            } = visible;
            if !items.warnings.is_empty() {
                card().fill(warning_fill()).show(ui, |ui| {
                    ui.set_width(width - 42.);
                    heading(ui, "Some backups need attention", 16.);
                    note(
                        ui,
                        "Backups that failed checks are excluded. They may still take up space.",
                    );
                    for warning in &items.warnings {
                        ui.add(
                            Label::new(RichText::new(tr(warning)).color(danger()))
                                .wrap()
                                .selectable(true),
                        );
                    }
                });
            }
            if kind != BackupKind::Registry {
                let bytes = folders.iter().fold(0u64, |n, f| n.saturating_add(f.bytes));
                ui.horizontal_wrapped(|ui| {
                    heading(
                        ui,
                        format!("Quarantined folders  ·  {}", folders.len()),
                        19.,
                    );
                    if bytes > 0 {
                        note(ui, human_bytes(bytes));
                    }
                    if (!items.folders.is_empty() || items.folder_warning)
                        && !cfg!(feature = "preview")
                        && button(ui, "Open storage", false).clicked()
                        && let Err(e) = crate::cleanup::show_storage()
                    {
                        self.dialog = Some(Dialog::Error(e));
                    }
                });
                if folders.is_empty() {
                    note(
                        ui,
                        if filtered {
                            "No folders match this search."
                        } else if items.warnings.is_empty() {
                            "Folders you move after a scan will appear here."
                        } else {
                            "No folders passed the current checks."
                        },
                    );
                }
                for backup in folders {
                    card().show(ui, |ui| {
                        ui.set_width(width - 42.);
                        raw_heading(ui, &backup.app, 17.);
                        ui.add(
                            Label::new(backup.original.display().to_string())
                                .wrap()
                                .selectable(true),
                        );
                        note(
                            ui,
                            format!(
                                "{}    ·    {}    ·    Moved {}",
                                human_bytes(backup.bytes),
                                crate::recovery_tools::integrity_label(backup, items.content_checked),
                                age(backup.created)
                            ),
                        );
                        ui.horizontal_wrapped(|ui| {
                            if button(ui, "Restore folder", false)
                                .on_hover_text(tr(
                                    "Preview files and check the destination before restoring.",
                                ))
                                .clicked()
                            {
                                preview = Some(crate::recovery_tools::Action::Preview(Box::new(
                                    backup.clone(),
                                )));
                            }
                            if backup.has_checksum() && button(ui, "Recover a file", false).clicked() {
                                preview = Some(crate::recovery_tools::Action::BrowseFiles(Box::new(
                                    backup.clone(),
                                )));
                            }
                            if self.prefs.excludes_path(&backup.original) {
                                note(ui, "Protected by your settings");
                            } else if danger_button(ui, "Delete permanently", false).clicked() {
                                self.acknowledged = false;
                                self.dialog = Some(Dialog::Purge(backup.clone()));
                            }
                        });
                    });
                }
            }
            if kind != BackupKind::Folders {
                ui.add_space(10.);
                ui.horizontal_wrapped(|ui| {
                    heading(ui, format!("Registry backups  ·  {}", registry.len()), 19.);
                    if (!items.registry.is_empty() || items.registry_warning)
                        && !cfg!(feature = "preview")
                        && button(ui, "Open registry backups", false).clicked()
                        && let Err(e) = crate::registry::show_storage()
                    {
                        self.dialog = Some(Dialog::Error(e));
                    }
                });
                note(
                    ui,
                    "Encrypted for this Windows account. Restoring a key keeps the backup and never replaces an existing key.",
                );
                if registry.is_empty() && filtered {
                    note(ui, "No registry backups match this search.");
                }
                for backup in registry {
                    card().show(ui, |ui| {
                        ui.set_width(width - 42.);
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(width - 205.);
                                ui.add(
                                    Label::new(RichText::new(backup.item.path()).font(bold(15.)))
                                        .wrap()
                                        .selectable(true),
                                );
                                note(
                                    ui,
                                    format!(
                                        "{}    ·    Saved {}",
                                        backup.item.summary(),
                                        age(backup.created)
                                    ),
                                );
                            });
                            if button(ui, "Restore key", false).clicked() {
                                self.dialog = Some(Dialog::RestoreKey(backup.clone()));
                            }
                        });
                    });
                }
            }
        });
        if let Some(action) = preview {
            self.start(ui.ctx(), Job::RecoveryTool(action));
        }
    }
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        let Some(mut dialog) = self.dialog.take() else {
            self.library.forget_history();
            return;
        };
        let mut dismiss = false;
        let sidebar = matches!(dialog, Dialog::Details(_));
        let mut window = Modal::new(Id::new(if sidebar { "app sidebar" } else { "dialog" }));
        if sidebar {
            window.area = window.area.anchor(Align2::RIGHT_CENTER, vec2(-8., 0.));
        }
        let modal = window
            .frame(card().inner_margin(24))
            .backdrop_color(Color32::from_black_alpha(95))
            .show(ctx, |ui| {
                dismiss = self.draw_dialog(ui, &mut dialog);
            });
        let close = dismiss || modal.should_close();
        if sidebar && close {
            self.library.forget_history();
        }
        if !close && self.dialog.is_none() {
            self.dialog = Some(dialog);
        } else if matches!(dialog, Dialog::Batch) {
            self.flow.end_queue_review();
        } else if matches!(dialog, Dialog::RecoverFile) {
            self.recovery_tools.clear_picker();
        } else if matches!(dialog, Dialog::Uninstall(_))
            && !self.task.as_ref().is_some_and(|task| task.wait.is_some())
        {
            // Covers Cancel, Escape, backdrop dismissal and leaving the wizard.
            self.baseline = None;
        }
    }

    fn draw_dialog(&mut self, ui: &mut Ui, dialog: &mut Dialog) -> bool {
        let mut dismiss = false;
        let ctx = &ui.ctx().clone();
        ui.set_width(470.);
        let limit = (ctx.screen_rect().height() - 250.).clamp(150., 420.);
        let uninstall = matches!(dialog, Dialog::Uninstall(_));
        if matches!(dialog, Dialog::Details(_)) {
            ui.set_min_height((ctx.screen_rect().height() - 74.).max(320.));
        }
        match dialog {
            Dialog::ChooseScan(apps) => {
                heading(ui, "Leftover scan", 21.);
                note(
                    ui,
                    "Several apps have this name. Choose the exact registration below.",
                );
                ScrollArea::vertical()
                    .id_salt("scan registrations")
                    .max_height(limit)
                    .show(ui, |ui| {
                        for app in apps {
                            let scope = if app.per_user {
                                "Per-user"
                            } else {
                                "System-wide"
                            };
                            let label = format!(
                                "{}  {}\n{}  ·  {}\n{}",
                                app.name,
                                app.version,
                                if app.publisher.is_empty() {
                                    tr("Unknown publisher")
                                } else {
                                    app.publisher.clone()
                                },
                                tr(scope),
                                app.id
                            );
                            if ui.add(Button::new(label).wrap()).clicked() {
                                self.start(ctx, Job::Scan(app.clone()));
                                dismiss = true;
                            }
                        }
                    });
                dismiss |= button(ui, "Cancel", false).clicked();
            }
            Dialog::Batch => dismiss = self.batch_dialog(ui, limit),
            Dialog::BatchPlan(plan) => dismiss = self.queue_plan_dialog(ui, limit, plan),
            Dialog::BatchResults => dismiss = self.batch_results(ui, limit),
            Dialog::ExportComparison(preview) => return self.comparison_dialog(ui, limit, preview),
            Dialog::ClearSnapshot(selection) => {
                heading(ui, "Clear saved snapshot?", 21.);
                ui.label(selection.label());
                note(
                    ui,
                    if selection.name.is_empty() {
                        "This clears the saved comparison baseline. Your installed apps and files stay in place."
                    } else {
                        "This removes the selected session and all its readings. Your installed apps and files stay in place."
                    },
                );
                ui.horizontal_wrapped(|ui| {
                    if button(ui, "Cancel", false).clicked() {
                        dismiss = true;
                    }
                    if button(ui, "Clear snapshot", true).clicked() {
                        dismiss = true;
                        self.start(
                            ctx,
                            Job::Extra(crate::extras::Action::SnapshotClear(selection.clone())),
                        );
                    }
                });
            }
            Dialog::Summary(s) => return self.summary_dialog(ui, limit, s),
            Dialog::Diagnostic(body) => {
                heading(ui, "Preview bug report", 21.);
                note(
                    ui,
                    "Edit the details below. Remove personal information before sharing. Nothing is sent automatically.",
                );
                ScrollArea::vertical()
                    .max_height((limit - 46.).max(115.))
                    .show(ui, |ui| {
                        ui.monospace(body.as_str());
                        for (title, field) in
                            ["Steps to reproduce", "Expected result", "Actual result"]
                                .into_iter()
                                .zip(&mut self.extras.feedback)
                        {
                            ui.label(tr(title));
                            ui.add(
                                egui::TextEdit::multiline(field)
                                    .desired_rows(2)
                                    .char_limit(1500)
                                    .desired_width(f32::INFINITY),
                            );
                        }
                    });
                ui.horizontal_wrapped(|ui| {
                    if button(ui,"Close",false).clicked(){dismiss=true;}
                    let copy=button(ui,"Copy report",false).clicked();
                    let github=button(ui,"Copy and open GitHub",true).clicked();
                    if copy || github{
                        let [steps,expected,actual]=&self.extras.feedback;
                        ctx.copy_text(format!("{body}\n\nSteps to reproduce:\n{steps}\nExpected result:\n{expected}\nActual result:\n{actual}"));
                    }
                    if github{ctx.open_url(egui::OpenUrl::new_tab("https://github.com/MoncefAfif/Unlatch/issues/new?template=bug_report.yml"));}
                    ui.hyperlink_to(tr("Open Discord"),"https://discord.gg/nwGXqeJ3NJ");
                });
            }
            Dialog::Details(app) | Dialog::Uninstall(app) => {
                let protected = self.prefs.protected(app);
                let cmd = inventory::preview(app);
                heading(
                    ui,
                    if uninstall {
                        "Uninstall this app?"
                    } else {
                        "App details"
                    },
                    22.,
                );
                ui.add_space(3.);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(38., 38.), Sense::hover());
                    tile(ui.painter(), r, self.icons.get(&app.icon), &app.name);
                    ui.vertical(|ui| {
                        ui.set_max_width(411.);
                        ui.add(Label::new(RichText::new(&app.name).font(bold(17.))).truncate())
                            .on_hover_text(&app.name);
                        ui.add(
                            Label::new(
                                RichText::new(if app.publisher.is_empty() {
                                    tr("Unknown publisher")
                                } else {
                                    app.publisher.clone()
                                })
                                .color(muted()),
                            )
                            .truncate(),
                        );
                    });
                });
                ui.separator();
                let details = ScrollArea::vertical()
                    .max_height(if uninstall {
                        (limit - 58.).max(85.)
                    } else {
                        (ctx.screen_rect().height() - 252.).max(112.)
                    })
                    .id_salt(if uninstall { "cmd" } else { "details" });
                details.show(ui, |ui| {
                    if !uninstall {
                        self.library.details(ui, &mut self.catalog, app);
                        self.space.details(ui, app);
                    }
                    if uninstall {
                        crate::workflow::timeline(ui, 0);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if !protected
                            && !cfg!(feature = "preview")
                            && ui.button(tr("Guided uninstall")).clicked()
                        {
                            dismiss = true;
                            self.baseline = None;
                            self.deep.start_for(ctx, app, false);
                            self.notice = None;
                            self.page = Page::Deep;
                        }
                        if ui.button(tr("Simulate cleanup")).clicked() {
                            dismiss = true;
                            self.deep.select(app);
                            self.notice = None;
                            self.page = Page::Deep;
                        }
                        if ui.button(tr("Signature and repair")).clicked() {
                            dismiss = true;
                            self.inspect_program(ctx, app.clone());
                        }
                        if uninstall {
                            if ui.button(tr("Create restore point")).clicked() {
                                dismiss = true;
                                self.restore_point(ctx, app.clone());
                            }
                        } else if ui
                            .button(tr(if protected {
                                "Unlock app"
                            } else {
                                "Protect app"
                            }))
                            .clicked()
                        {
                            dismiss = true;
                            self.toggle_lock(&app.id);
                        }
                    });
                    if uninstall {
                        note(
                            ui,
                            concat!(
                                "Only run a command you trust. An uninstaller can remove programs ",
                                "and data. Unlatch cannot undo those changes."
                            ),
                        );
                        note(
                            ui,
                            concat!(
                                "After the uninstaller exits, Unlatch will scan for leftovers. ",
                                "Moving folders requires separate confirmation."
                            ),
                        );
                    } else {
                        let scope = if app.per_user {
                            "Per-user"
                        } else {
                            "System-wide"
                        };
                        let view = if app.is_32bit { "32-bit" } else { "64-bit" };
                        field(
                            ui,
                            "Registration",
                            &format!(
                                "{}   ·   {view}   ·   {} {}",
                                tr(scope),
                                reported(app.size_kb),
                                tr("reported size")
                            ),
                        );
                        field(ui, "Version", &app.version);
                        field(ui, "Installed", &app.installed);
                        field(ui, "Location", &app.location);
                        field(ui, "Registry entry", &app.id);
                    }
                    if let Ok(command) = &cmd {
                        field(ui, "Uninstall command", command);
                    } else if let Err(message) = &cmd {
                        ui.label(RichText::new(tr(message.as_str())).color(danger()));
                        field(ui, "Registered command", &app.command);
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    if button(ui, if uninstall { "Cancel" } else { "Close" }, false).clicked() {
                        dismiss = true;
                    }
                    if !uninstall && button(ui, "Scan leftovers", false).clicked() {
                        dismiss = true;
                        self.start(ctx, Job::Scan(app.clone()));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if protected {
                            ui.label(tr("Protected"));
                        } else if cmd.is_ok() {
                            if button(
                                ui,
                                if uninstall {
                                    "Run uninstaller"
                                } else {
                                    "Uninstall"
                                },
                                true,
                            )
                            .clicked()
                            {
                                dismiss = true;
                                if uninstall {
                                    self.start(ctx, Job::Uninstall(app.clone()));
                                } else {
                                    self.dialog = Some(Dialog::Uninstall(app.clone()));
                                }
                            }
                        } else if button(ui, "Windows settings", false).clicked() {
                            dismiss = true;
                            if let Err(e) = inventory::open_settings() {
                                self.dialog = Some(Dialog::Error(e));
                            }
                        }
                    });
                });
            }
            Dialog::Move => {
                if self.scan_stale {
                    return true;
                }
                heading(ui, "Move selected folders?", 22.);
                note(
                    ui,
                    "These folders will leave their current locations. You can restore them from Recovery if the original paths are free. This does not free disk space.",
                );
                if let Some(report) = &self.scan
                    && report.blocked.is_none()
                {
                    let app = report.app.clone();
                    let plan = report.folder_plan(self.folder_mode, &self.prefs, &self.selected);
                    if plan.selected.is_empty()
                        || plan.selected.len() != self.selected.iter().filter(|&&v| v).count()
                    {
                        return true;
                    }
                    ui.strong(format!(
                        "{}  ·  {}  ·  {}",
                        tr("Selected"),
                        plan.selected.len(),
                        human_bytes(plan.selected_bytes)
                    ));
                    if self.folder_mode == FolderMode::KeepData {
                        note(
                            ui,
                            "Keep my data is on. Review the selected cache paths before continuing.",
                        );
                    } else {
                        ui.colored_label(danger(), tr("Whole folders can include saves, profiles and settings. Check each path."));
                    }
                    ScrollArea::vertical()
                        .max_height((limit - 90.).max(54.))
                        .show(ui, |ui| {
                            for entry in &plan.selected {
                                ui.add(Label::new(entry.path.display().to_string()).wrap());
                                if entry.preview.personal_data() {
                                    ui.colored_label(danger(), tr("Possible personal data"));
                                }
                                note(
                                    ui,
                                    format!("{} · {}", tr(&entry.reason), human_bytes(entry.bytes)),
                                );
                            }
                        });
                    ui.separator();
                    let submit = ui
                        .horizontal(|ui| {
                            if button(ui, "Cancel", false).clicked() {
                                dismiss = true;
                            }
                            button(ui, "Move to recovery", true).clicked()
                        })
                        .inner;
                    if submit {
                        dismiss = true;
                        let selected = plan.selected.into_iter().cloned().collect();
                        self.start(ctx, Job::Move(app, selected, self.folder_mode));
                    }
                } else {
                    dismiss = true;
                }
            }
            Dialog::RestoreGroup => dismiss = self.confirm_group(ui),
            Dialog::Restore(backup) => dismiss = self.confirm_restore(ui, backup, limit),
            Dialog::RecoverFile => dismiss = self.confirm_file(ui, limit),
            Dialog::Purge(backup) => {
                heading(ui, "Delete this quarantine copy?", 22.);
                // Keep the warning, acknowledgement and buttons visible even when
                // a long path needs to scroll. Never reuse another item's offset.
                ScrollArea::vertical()
                    .max_height(limit - 82.)
                    .id_salt(("purge", &backup.id))
                    .show(ui, |ui| {
                        field(ui, "App", &backup.app);
                        field(
                            ui,
                            "Original location",
                            &backup.original.display().to_string(),
                        );
                        field(ui, "Quarantine ID", &backup.id);
                    });
                let message = format!(
                    "Delete all files in this quarantine copy ({}). This skips the Recycle Bin.",
                    human_bytes(backup.bytes)
                );
                ui.label(RichText::new(tr(message.as_str())).color(danger()));
                note(ui, "The original path and registry backups are untouched.");
                ui.checkbox(
                    &mut self.acknowledged,
                    tr("I understand this cannot be undone."),
                );
                ui.separator();
                ui.horizontal(|ui| {
                    if button(ui, "Cancel", false).clicked() {
                        dismiss = true;
                    }
                    ui.add_enabled_ui(self.acknowledged, |ui| {
                        if danger_button(ui, "Delete permanently", true).clicked() {
                            dismiss = true;
                            self.start(ctx, Job::Purge(backup.clone()));
                        }
                    });
                });
            }
            Dialog::RemoveKey(key) => {
                if self.scan_stale {
                    return true;
                }
                heading(ui, "Back up and remove this key?", 22.);
                ScrollArea::vertical()
                    .max_height(limit - 82.)
                    .id_salt(("remove key", key.path()))
                    .show(ui, |ui| {
                        field(ui, "Registry path", &key.path());
                        note(ui, key.summary());
                    });
                ui.label(RichText::new(tr("Removal includes all subkeys and values. Check that no other app needs these settings.")).color(danger()));
                note(
                    ui,
                    "Unlatch verifies an encrypted backup before removal. Recovery restores values and subkeys with inherited permissions.",
                );
                ui.checkbox(
                    &mut self.acknowledged,
                    tr("I checked the path and want to remove this key."),
                );
                ui.separator();
                ui.horizontal(|ui| {
                    if button(ui, "Cancel", false).clicked() {
                        dismiss = true;
                    }
                    ui.add_enabled_ui(self.acknowledged, |ui| {
                        if danger_button(ui, "Back up and remove", true).clicked() {
                            dismiss = true;
                            if let Some(report) = &self.scan
                                && report.blocked.is_none()
                                && report.registry.contains(key)
                            {
                                self.start(ctx, Job::RemoveKey(report.app.clone(), key.clone()));
                            }
                        }
                    });
                });
            }
            Dialog::RestoreKey(backup) => {
                heading(ui, "Restore this registry key?", 22.);
                ScrollArea::vertical()
                    .max_height(limit)
                    .id_salt(("restore key", &backup.id))
                    .show(ui, |ui| {
                        field(ui, "Registry path", &backup.item.path());
                        note(ui, backup.item.summary());
                        field(ui, "Backup ID", &backup.id);
                    });
                note(
                    ui,
                    "Restores the saved values and subkeys with inherited permissions. If the path already exists, nothing will change.",
                );
                ui.horizontal(|ui| {
                    if button(ui, "Cancel", false).clicked() {
                        dismiss = true;
                    }
                    if button(ui, "Restore key", true).clicked() {
                        dismiss = true;
                        self.start(ctx, Job::RestoreKey(backup.clone()));
                    }
                });
            }
            Dialog::ClearHistory => {
                heading(ui, "Clear cleanup history?", 22.);
                if !self.history_failed
                    && (!self.history_query.trim().is_empty() || self.history_status.is_some())
                {
                    ui.colored_label(
                        danger(),
                        tr("This clears every action, including hidden results."),
                    );
                }
                note(
                    ui,
                    "This permanently erases the local activity log. Quarantined folders and registry backups stay in Recovery.",
                );
                ui.separator();
                ui.horizontal(|ui| {
                    if button(ui, "Cancel", false).clicked() {
                        dismiss = true;
                    }
                    if danger_button(ui, "Clear history", true).clicked() {
                        let reviewed = (!self.history_failed).then(|| self.history.clone());
                        self.start(ctx, Job::ClearHistory(reviewed));
                        dismiss = true;
                    }
                });
            }
            Dialog::About => {
                heading(ui, concat!("Unlatch  ", env!("CARGO_PKG_VERSION")), 22.);
                note(
                    ui,
                    "A Windows desktop uninstaller built in Rust. This app reads desktop uninstall registrations and relies on the uninstaller provided by each vendor.",
                );
                note(
                    ui,
                    "The list excludes Store packages and hidden system components. Sizes and dates are estimates supplied by installers.",
                );
                field(
                    ui,
                    "Local recovery storage",
                    r"%LOCALAPPDATA%\Unlatch\Quarantine",
                );
                field(
                    ui,
                    "Encrypted registry backups",
                    r"%LOCALAPPDATA%\Unlatch\RegistryBackups",
                );
                ui.hyperlink_to(
                    tr("Source code and MIT license"),
                    env!("CARGO_PKG_REPOSITORY"),
                );
                ui.separator();
                if button(ui, "Close", false).clicked() {
                    dismiss = true;
                }
            }
            Dialog::InventoryWarnings => {
                heading(ui, "Incomplete app list", 21.);
                note(
                    ui,
                    "Windows could not read every registration. Refresh to retry.",
                );
                ScrollArea::vertical().max_height(limit).show(ui, |ui| {
                    for warning in &self.catalog.warnings {
                        ui.add(Label::new(tr(warning)).wrap().selectable(true));
                    }
                });
                if button(ui, "Close", false).clicked() {
                    dismiss = true;
                }
            }
            Dialog::Error(message) => {
                heading(ui, "Couldn’t complete the action", 21.);
                ScrollArea::vertical().max_height(limit).show(ui, |ui| {
                    ui.add(Label::new(tr(message)).wrap().selectable(true));
                });
                if button(ui, "Preview bug report", false).clicked() {
                    self.diagnostics(Some(message));
                    dismiss = true;
                }
                if button(ui, "Close", false).clicked() {
                    dismiss = true;
                }
            }
        }
        dismiss
    }
}

fn field(ui: &mut Ui, key: &str, value: &str) {
    if value.is_empty() {
        return;
    }
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.;
        ui.label(RichText::new(tr(key)).font(bold(13.)).color(muted()));
        ui.add(Label::new(value).wrap().selectable(true));
    });
}
