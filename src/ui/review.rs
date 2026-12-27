use super::*;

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
    let label = RichText::new(format!("  {title}  "))
        .font(bold(14.))
        .color(if solid { WHITE } else { DANGER });
    ui.add(
        Button::new(label)
            .min_size(vec2(60., 36.))
            .corner_radius(7)
            .fill(if solid { DANGER } else { WHITE })
            .stroke((1., if solid { DANGER } else { EDGE })),
    )
}

impl App {
    pub(super) fn scan_target(&self) -> Program {
        if let Some(report) = &self.scan {
            return report.app.clone();
        }
        let name = self.target.trim();
        self.catalog
            .apps
            .iter()
            .find(|app| app.name.eq_ignore_ascii_case(name))
            .cloned()
            .unwrap_or_else(|| Program {
                name: name.to_owned(),
                ..Default::default()
            })
    }

    pub(super) fn leftovers(&mut self, ui: &mut Ui, focus: bool) {
        let bar = row_rect(ui, 42.);
        if search_input(
            ui,
            inset(bar, 0., bar.width() - 130.),
            &mut self.target,
            "Exact app name, e.g. Example Editor",
            focus,
        ) {
            self.scan = None;
            self.notice = None;
        }
        let scan = inset(bar, bar.width() - 118., 118.);
        let enabled = !self.target.trim().is_empty();
        let response = press(ui, scan, "scan");
        ui.painter()
            .rect_filled(scan, 8, if enabled { ACCENT } else { EDGE });
        ui.painter().text(
            scan.center(),
            Align2::CENTER_CENTER,
            if self.scan.is_some() {
                "Scan again"
            } else {
                "Scan"
            },
            bold(14.),
            if enabled { WHITE } else { MUTED },
        );
        if enabled
            && (response.clicked()
                || ui.input(|i| i.key_pressed(Key::Enter))
                    && self.dialog.is_none()
                    && ui.ctx().wants_keyboard_input())
        {
            self.refresh(ui.ctx());
        }
        ui.add_space(12.);
        ScrollArea::vertical()
            .id_salt("scan results")
            .show(ui, |ui| self.scan_results(ui));
    }
    fn scan_results(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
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
        if report.installed {
            card()
                .fill(Color32::from_rgb(255, 249, 234))
                .show(ui, |ui| {
                    ui.set_width(width - 42.);
                    heading(ui, "Windows still lists this app", 16.);
                    note(
                        ui,
                        "Finish the uninstall and scan again to enable folder moves.",
                    );
                });
        }
        card().show(ui, |ui| {
            ui.set_width(width - 42.);
            heading(
                ui,
                format!("AppData folders  ·  {}", report.found.len()),
                18.,
            );
            if report.found.is_empty() {
                note(
                    ui,
                    concat!(
                        "No eligible matches. Unlatch skips links, unreadable folders and ",
                        "folders that appear to be shared or in use."
                    ),
                );
            } else {
                note(
                    ui,
                    concat!(
                        "Other apps can use the same name. Check each path for settings, ",
                        "saves or personal files before moving it."
                    ),
                );
                for (i, entry) in report.found.iter().enumerate() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.add_enabled(
                            !report.installed,
                            Checkbox::without_text(&mut self.selected[i]),
                        );
                        ui.vertical(|ui| {
                            ui.set_max_width((ui.available_width() - 20.).max(50.));
                            ui.add(
                                Label::new(
                                    RichText::new(entry.path.display().to_string()).font(bold(14.)),
                                )
                                .wrap()
                                .selectable(true),
                            );
                            note(
                                ui,
                                format!("{}    ·    {}", entry.reason, human_bytes(entry.bytes)),
                            );
                        });
                    });
                }
                let n = self.selected.iter().filter(|v| **v).count();
                ui.add_space(4.);
                ui.add_enabled_ui(n > 0 && !report.installed, |ui| {
                    if button(ui, &format!("Move to recovery ({n})"), true).clicked() {
                        self.dialog = Some(Dialog::Move);
                    }
                });
            }
        });
        card().show(ui, |ui| {
            ui.set_width(width - 42.);
            heading(
                ui,
                format!("Registry keys  ·  {}", report.registry.len()),
                18.,
            );
            if report.registry.is_empty() && report.warnings.is_empty() {
                note(ui, "No matching top-level Software keys found.");
            }
            for warning in &report.warnings {
                note(ui, warning);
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
                            ui.set_width(width - 227.);
                            field(ui, "Registry path", &key.path());
                            note(ui, key.summary());
                        });
                        ui.add_enabled_ui(!report.installed, |ui| {
                            if button(ui, "Review key", false).clicked() {
                                self.acknowledged = false;
                                self.dialog = Some(Dialog::RemoveKey(key.clone()));
                            }
                        });
                    });
                }
            }
        });
    }
    pub(super) fn recovery(&mut self, ui: &mut Ui) {
        ScrollArea::vertical()
            .id_salt("recovery list")
            .show(ui, |ui| self.recovery_list(ui));
    }
    fn recovery_list(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let items = &self.recovery_items;
        for warning in &items.warnings {
            ui.label(RichText::new(warning).color(DANGER));
        }
        let bytes = items
            .folders
            .iter()
            .fold(0u64, |n, f| n.saturating_add(f.bytes));
        ui.horizontal(|ui| {
            heading(
                ui,
                format!("Quarantined folders  ·  {}", items.folders.len()),
                19.,
            );
            if bytes > 0 {
                note(ui, human_bytes(bytes));
            }
            if !items.folders.is_empty()
                && !cfg!(feature = "preview")
                && button(ui, "Open storage", false).clicked()
                && let Err(e) = crate::cleanup::show_storage()
            {
                self.dialog = Some(Dialog::Error(e));
            }
        });
        if items.folders.is_empty() {
            note(ui, "Folders you move after a scan will appear here.");
        }
        for backup in &items.folders {
            card().show(ui, |ui| {
                ui.set_width(width - 42.);
                heading(ui, &backup.app, 17.);
                ui.add(
                    Label::new(backup.original.display().to_string())
                        .wrap()
                        .selectable(true),
                );
                note(
                    ui,
                    format!(
                        "{}    ·    Moved {}",
                        human_bytes(backup.bytes),
                        age(backup.created)
                    ),
                );
                ui.horizontal(|ui| {
                    if button(ui, "Restore folder", false).clicked() {
                        self.dialog = Some(Dialog::Restore(backup.clone()));
                    }
                    if danger_button(ui, "Delete permanently", false).clicked() {
                        self.acknowledged = false;
                        self.dialog = Some(Dialog::Purge(backup.clone()));
                    }
                });
            });
        }
        ui.add_space(10.);
        heading(
            ui,
            format!("Registry backups  ·  {}", items.registry.len()),
            19.,
        );
        note(
            ui,
            "Encrypted for this Windows account. Restoring a key keeps the backup and never replaces an existing key.",
        );
        for backup in &items.registry {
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
    pub(super) fn dialogs(&mut self, ctx: &Context) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let mut dismiss = false;
        let modal = Modal::new(Id::new("dialog"))
            .frame(card().inner_margin(24))
            .backdrop_color(Color32::from_black_alpha(95))
            .show(ctx, |ui| {
                dismiss = self.draw_dialog(ui, &dialog);
            });
        if !dismiss && !modal.should_close() {
            self.dialog = Some(dialog);
        }
    }

    fn draw_dialog(&mut self, ui: &mut Ui, dialog: &Dialog) -> bool {
        let mut dismiss = false;
        let ctx = &ui.ctx().clone();
        ui.set_width(470.);
        let limit = (ctx.screen_rect().height() - 250.).clamp(150., 420.);
        match dialog {
            Dialog::Details(app) | Dialog::Uninstall(app) => {
                let uninstall = matches!(&dialog, Dialog::Uninstall(_));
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
                    tile(
                        ui.painter(),
                        r,
                        self.textures.get(&app.id).map(|t| t.id()),
                        &app.name,
                    );
                    ui.vertical(|ui| {
                        ui.set_max_width(411.);
                        ui.add(Label::new(RichText::new(&app.name).font(bold(17.))).truncate())
                            .on_hover_text(&app.name);
                        ui.add(
                            Label::new(
                                RichText::new(if app.publisher.is_empty() {
                                    "Unknown publisher"
                                } else {
                                    &app.publisher
                                })
                                .color(MUTED),
                            )
                            .truncate(),
                        );
                    });
                });
                ui.separator();
                let details = ScrollArea::vertical()
                    .max_height(limit - 55.)
                    .id_salt(if uninstall { "cmd" } else { "details" });
                details.show(ui, |ui| {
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
                                "{scope}   ·   {view} view   ·   {} reported size",
                                reported(app.size_kb)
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
                        ui.label(RichText::new(message).color(DANGER));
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
                        if cmd.is_ok() {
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
                heading(ui, "Move selected folders?", 22.);
                note(
                    ui,
                    "These folders will leave their current locations. You can restore them from Recovery if the original paths are free. This does not free disk space.",
                );
                if let Some(report) = &self.scan {
                    let app = report.app.clone();
                    let selected: Vec<_> = report
                        .found
                        .iter()
                        .zip(&self.selected)
                        .filter(|(_, v)| **v)
                        .map(|(f, _)| f.clone())
                        .collect();
                    ScrollArea::vertical().max_height(limit).show(ui, |ui| {
                        for entry in &selected {
                            ui.add(Label::new(entry.path.display().to_string()).wrap());
                        }
                    });
                    ui.separator();
                    ui.horizontal(|ui| {
                        if button(ui, "Cancel", false).clicked() {
                            dismiss = true;
                        }
                        if button(ui, "Move to recovery", true).clicked() {
                            dismiss = true;
                            self.start(ctx, Job::Move(app, selected));
                        }
                    });
                } else {
                    dismiss = true;
                }
            }
            Dialog::Restore(backup) => {
                heading(ui, "Restore this folder?", 22.);
                note(
                    ui,
                    "Unlatch will stop if another folder already exists at the original location.",
                );
                field(
                    ui,
                    "Original location",
                    &backup.original.display().to_string(),
                );
                ui.horizontal(|ui| {
                    if button(ui, "Cancel", false).clicked() {
                        dismiss = true;
                    }
                    if button(ui, "Restore folder", true).clicked() {
                        dismiss = true;
                        self.start(ctx, Job::Restore(backup.clone()));
                    }
                });
            }
            Dialog::Purge(backup) => {
                heading(ui, "Delete this quarantine copy?", 22.);
                field(ui, "App", &backup.app);
                field(
                    ui,
                    "Original location",
                    &backup.original.display().to_string(),
                );
                field(ui, "Quarantine ID", &backup.id);
                let message = format!(
                    "Delete all files in this quarantine copy ({}). This skips the Recycle Bin.",
                    human_bytes(backup.bytes)
                );
                ui.label(RichText::new(message).color(DANGER));
                note(ui, "The original path and registry backups are untouched.");
                ui.checkbox(
                    &mut self.acknowledged,
                    "I understand this cannot be undone.",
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
                heading(ui, "Back up and remove this key?", 22.);
                field(ui, "Registry path", &key.path());
                note(ui, key.summary());
                ui.label(RichText::new("Removal includes all subkeys and values. Check that no other app needs these settings.").color(DANGER));
                note(
                    ui,
                    "Unlatch verifies an encrypted backup before removal. Recovery restores values and subkeys with inherited permissions.",
                );
                ui.checkbox(
                    &mut self.acknowledged,
                    "I checked the path and want to remove this key.",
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
                                && !report.installed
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
                field(ui, "Registry path", &backup.item.path());
                note(ui, backup.item.summary());
                field(ui, "Backup ID", &backup.id);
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
                ui.hyperlink_to("Source code and MIT license", env!("CARGO_PKG_REPOSITORY"));
                ui.separator();
                if button(ui, "Close", false).clicked() {
                    dismiss = true;
                }
            }
            Dialog::Error(message) => {
                heading(ui, "Couldn’t complete the action", 21.);
                ScrollArea::vertical().max_height(limit).show(ui, |ui| {
                    ui.add(Label::new(message).wrap().selectable(true));
                });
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
        ui.label(RichText::new(key).font(bold(13.)).color(MUTED));
        ui.add(Label::new(value).wrap().selectable(true));
    });
}
