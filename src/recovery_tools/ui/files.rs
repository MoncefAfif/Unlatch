use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    Path,
    Largest,
}

pub(in crate::recovery_tools) struct FilePicker {
    index: Box<cleanup::FileIndex>,
    query: String,
    order: Order,
    ordered: Vec<usize>,
    rows: Vec<usize>,
    bytes: u64,
    selected: Option<usize>,
    checked: Vec<usize>,
    reviewing_set: bool,
}

impl FilePicker {
    pub(super) fn new(index: Box<cleanup::FileIndex>) -> Self {
        let count = index.rows().len();
        let mut picker = Self {
            ordered: (0..count).collect(),
            index,
            query: String::new(),
            order: Order::Path,
            rows: Vec::new(),
            bytes: 0,
            selected: None,
            checked: Vec::new(),
            reviewing_set: false,
        };
        picker.sort();
        picker
    }

    fn sort(&mut self) {
        // Only reorder IDs. A rendered row number must never become a file ID.
        let index = &self.index;
        let largest = self.order == Order::Largest;
        self.ordered.sort_unstable_by_key(|&id| {
            index
                .file(id)
                .map(|(path, bytes)| (std::cmp::Reverse(if largest { bytes } else { 0 }), path))
        });
        self.filter();
    }

    fn filter(&mut self) {
        let query = search_query(&self.query);
        let base = self
            .index
            .backup()
            .original
            .to_string_lossy()
            .to_lowercase();
        let relative = query
            .strip_prefix(&base)
            .and_then(|tail| tail.strip_prefix('\\'));
        self.rows.clear();
        self.bytes = 0;
        for &id in &self.ordered {
            let Some((path, bytes)) = self.index.file(id) else {
                continue;
            };
            if query.is_empty()
                || match relative {
                    Some(prefix) => path.to_lowercase().starts_with(prefix),
                    None => path.to_lowercase().contains(&query),
                }
            {
                self.rows.push(id);
                self.bytes = self.bytes.saturating_add(bytes);
            }
        }
        self.checked.retain(|id| self.rows.contains(id));
    }

    fn choose(&mut self, ui: &mut Ui, limit: f32) {
        heading(ui, "Recover a file", 22.);
        ui.add(egui::Label::new(RichText::new(&self.index.backup().app).color(ink())).truncate());
        let mut changed = ui
            .add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(tr("Search by filename or path"))
                    .desired_width(f32::INFINITY)
                    .char_limit(256),
            )
            .changed();
        let order = self.order;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.order, Order::Path, tr("By path"));
            ui.selectable_value(&mut self.order, Order::Largest, tr("Largest first"));
            if !self.query.is_empty() && ui.small_button(tr("Clear search")).clicked() {
                self.query.clear();
                changed = true;
            }
        });
        if order != self.order {
            self.sort();
            changed = true;
        } else if changed {
            self.filter();
        }
        ui.horizontal_wrapped(|ui| {
            note(
                ui,
                format!(
                    "{}  ·  {} / {}  ·  {}",
                    tr("Files"),
                    self.rows.len(),
                    self.ordered.len(),
                    human_bytes(self.bytes)
                ),
            );
            if self.index.skipped() > 0 {
                note(
                    ui,
                    format!(
                        "{}  ·  {}",
                        tr("Unsupported names skipped"),
                        self.index.skipped()
                    ),
                );
            }
        });
        if self.rows.is_empty() {
            note(
                ui,
                if self.ordered.is_empty() {
                    "No files available for individual recovery."
                } else {
                    "No matching files."
                },
            );
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let total = self
                .checked
                .iter()
                .filter_map(|id| self.index.file(*id))
                .fold(0u64, |n, (_, size)| n.saturating_add(size));
            if ui
                .add_enabled_ui(!self.checked.is_empty(), |ui| {
                    button(ui, "Review files", true)
                })
                .inner
                .clicked()
            {
                if let [id] = self.checked.as_slice() {
                    self.selected = Some(*id);
                } else {
                    self.reviewing_set = true;
                }
            }
            note(
                ui,
                format!(
                    "{}  ·  {} / 64  ·  {}",
                    tr("Selected"),
                    self.checked.len(),
                    human_bytes(total)
                ),
            );
            if !self.checked.is_empty() && ui.small_button(tr("Clear selection")).clicked() {
                self.checked.clear();
            }
        });
        let mut area = ScrollArea::vertical()
            .id_salt(("recovery files", &self.index.backup().id))
            .max_height((limit - 150.).max(70.));
        if changed {
            area = area.vertical_scroll_offset(0.);
        }
        area.show_rows(ui, 30., self.rows.len(), |ui, rows| {
            for &i in &self.rows[rows] {
                let Some((name, bytes)) = self.index.file(i) else {
                    continue;
                };
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        let mut checked = self.checked.contains(&i);
                        if ui
                            .add_enabled(
                                checked || self.checked.len() < 64,
                                egui::Checkbox::without_text(&mut checked),
                            )
                            .changed()
                        {
                            if checked {
                                self.checked.push(i);
                            } else {
                                self.checked.retain(|id| *id != i);
                            }
                        }
                        let width = (ui.available_width() - 98.).max(60.);
                        if ui
                            .add_sized(
                                [width, 30.],
                                egui::Button::new(path_label(ui, name, width)).truncate(),
                            )
                            .on_hover_text(name)
                            .clicked()
                        {
                            self.selected = Some(i);
                        }
                        note(ui, human_bytes(bytes));
                    })
                });
            }
        });
    }

    fn review_files(&self, ui: &mut Ui, limit: f32) {
        heading(ui, "Recover selected files?", 22.);
        note(
            ui,
            "Each file goes into a separate numbered folder. The backup stays in Recovery.",
        );
        ScrollArea::vertical()
            .id_salt(("recover set", &self.index.backup().id))
            .max_height((limit - 42.).max(80.))
            .show(ui, |ui| {
                for &i in &self.checked {
                    if let Some((name, size)) = self.index.file(i)
                        && let Some(path) = self.index.multi_destination(i)
                    {
                        note(
                            ui,
                            format!("{}  ·  {}", human_bytes(size), tr("SHA-256 verified")),
                        );
                        ui.add(Label::new(name).wrap().selectable(true));
                        note(ui, "Copy to");
                        ui.add(
                            Label::new(path.display().to_string())
                                .wrap()
                                .selectable(true),
                        );
                        ui.separator();
                    }
                }
            });
    }

    fn review(&self, ui: &mut Ui, i: usize, limit: f32) {
        heading(ui, "Recover this file?", 22.);
        ScrollArea::vertical()
            .max_height(limit)
            .id_salt(("recover one", &self.index.backup().id, i))
            .show(ui, |ui| {
                let Some((name, size)) = self.index.file(i) else {
                    return;
                };
                let Some(destination) = self.index.destination(i) else {
                    return;
                };
                raw_heading(ui, &self.index.backup().app, 16.);
                note(
                    ui,
                    format!("{}   ·   {}", human_bytes(size), tr("SHA-256 verified")),
                );
                note(ui, "Original location");
                let original = self.index.backup().original.join(name);
                ui.add(
                    Label::new(original.display().to_string())
                        .wrap()
                        .selectable(true),
                );
                note(ui, "Copy to");
                ui.add(
                    Label::new(destination.display().to_string())
                        .wrap()
                        .selectable(true),
                );
                note(
                    ui,
                    "The entire backup stays in Recovery. No existing files will be replaced.",
                );
            });
    }
}

// Keep the filename and extension visible when several paths share a long prefix.
// Measure a bounded suffix even if a path is thousands of characters long.
pub(super) fn path_label<'a>(ui: &Ui, path: &'a str, width: f32) -> std::borrow::Cow<'a, str> {
    use std::borrow::Cow;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let available = width - ui.spacing().button_padding.x * 2. - 6.;
    ui.fonts(|fonts| {
        let mut remaining = available - fonts.glyph_width(&font, '…');
        let mut start = path.len();
        for (i, ch) in path.char_indices().rev().take(128) {
            remaining -= fonts.glyph_width(&font, ch);
            if remaining < 0. {
                break;
            }
            start = i;
        }
        if start == 0 {
            Cow::Borrowed(path)
        } else {
            Cow::Owned(format!("…{}", &path[start..]))
        }
    })
}

impl Tools {
    pub(crate) fn clear_picker(&mut self) {
        self.picker = None;
    }
}

impl App {
    pub(crate) fn confirm_file(&mut self, ui: &mut Ui, limit: f32) -> bool {
        let Some(picker) = self.recovery_tools.picker.as_mut() else {
            return true;
        };
        let selected = picker.selected;
        let reviewing_set = picker.reviewing_set;
        if let Some(i) = selected {
            picker.review(ui, i, limit);
        } else if reviewing_set {
            picker.review_files(ui, limit);
        } else {
            picker.choose(ui, limit);
        }
        ui.add_space(8.);
        let mut cancel = false;
        let mut copy = false;
        ui.horizontal_wrapped(|ui| {
            cancel = button(ui, "Cancel", false).clicked();
            if reviewing_set {
                if button(ui, "Back to results", false).clicked() {
                    picker.reviewing_set = false;
                }
                copy = button(ui, "Copy files", true).clicked();
            } else if selected.is_some() {
                if button(ui, "Choose another file", false).clicked() {
                    picker.selected = None;
                }
                copy = button(ui, "Copy file", true).clicked();
            }
        });
        if copy && let Some(picker) = self.recovery_tools.picker.take() {
            let action = if let Some(i) = selected {
                Action::RecoverFile(picker.index, i)
            } else {
                Action::RecoverFiles(picker.index, picker.checked)
            };
            self.start(ui.ctx(), Job::RecoveryTool(action));
            return true;
        }
        cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_files_leave_the_copy_set_and_ids_survive_sorting() {
        let mut picker = FilePicker::new(Box::new(cleanup::FileIndex::sample()));
        picker.checked = vec![1, 0];
        picker.order = Order::Largest;
        picker.sort();
        assert_eq!(picker.checked, [1, 0]);
        picker.query = "world.sav".into();
        picker.filter();
        assert_eq!(picker.checked, [1]);
        picker.query.clear();
        picker.filter();
        assert_eq!(picker.checked, [1]);
    }

    #[test]
    fn selective_recovery_preserves_a_unicode_suffix_on_deep_paths() {
        let ctx = egui::Context::default();
        crate::style::setup(&ctx);
        let path = format!("{}résumé.sav", "資料\\".repeat(800));
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let label = path_label(ui, &path, 230.);
                assert!(label.starts_with('…') && label.ends_with("résumé.sav"));
                assert_eq!(path_label(ui, "résumé.sav", 230.), "résumé.sav");
            });
        });
    }

    #[test]
    fn selective_recovery_accepts_a_quoted_original_path_and_resets_empty_totals() {
        let mut picker = FilePicker::new(Box::new(cleanup::FileIndex::sample()));
        picker.query = format!(
            r#""{}\GAMES\world.sav""#,
            picker.index.backup().original.display()
        );
        picker.filter();
        assert_eq!(picker.rows, [1]);
        assert_eq!(picker.bytes, 128);
        picker.query = "nothing here".into();
        picker.filter();
        assert!(picker.rows.is_empty());
        assert_eq!(picker.bytes, 0);
        picker.query.clear();
        picker.filter();
        assert_eq!(picker.bytes, 2176);
    }
}
