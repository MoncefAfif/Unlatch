use super::*;

pub(in crate::recovery_tools) struct FilePicker {
    index: Box<cleanup::FileIndex>,
    query: String,
    rows: Vec<usize>,
    selected: Option<usize>,
}

impl FilePicker {
    pub(super) fn new(index: Box<cleanup::FileIndex>) -> Self {
        Self {
            rows: index.rows().map(|(i, _)| i).collect(),
            index,
            query: String::new(),
            selected: None,
        }
    }

    fn filter(&mut self) {
        let query = self.query.trim().to_lowercase();
        self.rows = self
            .index
            .rows()
            .filter(|(_, name)| query.is_empty() || name.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect();
    }

    fn choose(&mut self, ui: &mut Ui, limit: f32) {
        heading(ui, "Recover a file", 22.);
        ui.add(egui::Label::new(RichText::new(&self.index.backup().app).color(ink())).truncate());
        let changed = ui
            .add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text(tr("Search by filename or path"))
                    .desired_width(f32::INFINITY)
                    .char_limit(256),
            )
            .changed();
        if changed {
            self.filter();
        }
        ui.horizontal_wrapped(|ui| {
            note(ui, format!("{}  ·  {}", tr("Files"), self.rows.len()));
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
            note(ui, "No matching files.");
            return;
        }
        let mut area = ScrollArea::vertical()
            .id_salt(("recovery files", &self.index.backup().id))
            .max_height((limit - 72.).max(70.));
        if changed {
            area = area.vertical_scroll_offset(0.);
        }
        area.show_rows(ui, 30., self.rows.len(), |ui, rows| {
            for &i in &self.rows[rows] {
                let Some((name, bytes)) = self.index.file(i) else {
                    continue;
                };
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 98.).max(60.);
                    if ui
                        .add_sized([width, 30.], egui::Button::new(name).truncate())
                        .on_hover_text(name)
                        .clicked()
                    {
                        self.selected = Some(i);
                    }
                    note(ui, human_bytes(bytes));
                });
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
        if let Some(i) = selected {
            picker.review(ui, i, limit);
        } else {
            picker.choose(ui, limit);
        }
        ui.add_space(8.);
        let mut cancel = false;
        let mut copy = false;
        ui.horizontal_wrapped(|ui| {
            cancel = button(ui, "Cancel", false).clicked();
            if selected.is_some() {
                if button(ui, "Choose another file", false).clicked() {
                    picker.selected = None;
                }
                copy = button(ui, "Copy file", true).clicked();
            }
        });
        if copy
            && let Some(i) = selected
            && let Some(picker) = self.recovery_tools.picker.take()
        {
            self.start(
                ui.ctx(),
                Job::RecoveryTool(Action::RecoverFile(picker.index, i)),
            );
            return true;
        }
        cancel
    }
}
