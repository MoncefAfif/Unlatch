use super::*;
use crate::inventory::Program;
use egui::{FontId, Rect};

fn metric(ui: &mut Ui, title: &str, amount: String, caption: String, color: Color32) {
    card()
        .inner_margin(Margin::symmetric(15, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            note(ui, title);
            ui.label(RichText::new(amount).font(bold(25.)).color(color));
            ui.label(RichText::new(caption).size(13.).color(muted()));
        });
}

fn track(ui: &Ui, rect: Rect, fraction: f32, color: Color32) {
    let p = ui.painter();
    p.rect_filled(rect, 5, divider());
    if fraction > 0. {
        let mut bar = rect;
        bar.set_width((rect.width() * fraction.min(1.)).max(2.));
        p.rect_filled(bar, 5, color);
    }
}

fn largest(ui: &mut Ui, apps: &[Program], count: &mut usize, selected: &mut Option<Program>) {
    if *count == 0 {
        *count = 4;
    }
    let mut ranked: Vec<_> = apps.iter().filter(|a| a.size_kb > 0).collect();
    ranked.sort_by_key(|a| std::cmp::Reverse(a.size_kb));
    card()
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                heading(ui, "Largest installed apps", 17.);
                note(ui, "Reported size");
                for n in [4, 10, 20] {
                    ui.selectable_value(count, n, n.to_string());
                }
                note(ui, "Select a bar for details");
            });
            let Some(first) = ranked.first() else {
                note(ui, "Unknown");
                return;
            };
            for (i, app) in ranked.iter().take(*count).enumerate() {
                let row = row_rect(ui, 24.);
                let w = (row.width() * 0.36).min(240.);
                let bar = Rect::from_center_size(
                    egui::pos2(row.center().x + (w - 84.) * 0.5, row.center().y),
                    vec2((row.width() - w - 84.).max(1.), 8.),
                );
                text_line(
                    ui.painter(),
                    inset(row, 0., w - 12.),
                    &app.name,
                    FontId::proportional(14.),
                    ink(),
                );
                let response = press(ui, row, ("largest", i)).on_hover_text(&app.name);
                let ratio = app.size_kb as f32 / first.size_kb as f32;
                let len = ui
                    .ctx()
                    .animate_value_with_time(response.id.with("length"), ratio, 0.18);
                track(
                    ui,
                    bar,
                    len,
                    if response.hovered() || response.has_focus() {
                        green()
                    } else {
                        accent()
                    },
                );
                if response.clicked() {
                    *selected = Some((*app).clone());
                }
                ui.painter().text(
                    row.right_center(),
                    Align2::RIGHT_CENTER,
                    reported(app.size_kb),
                    bold(14.),
                    ink(),
                );
            }
        });
}

impl App {
    pub(crate) fn dashboard(&mut self, ui: &mut Ui, ctx: &Context) {
        #[cfg(feature = "preview")]
        self.recovery_tools
            .disk
            .get_or_insert_with(|| Box::new(Disk::sample()));
        let Some(disk) = self.recovery_tools.disk.as_ref() else {
            if self.task.is_none() {
                note(ui, "Unknown");
            } else {
                ui.spinner();
            }
            return;
        };
        let apps = &self.catalog.apps;
        let total = apps
            .iter()
            .fold(0u64, |sum, a| sum.saturating_add(a.size_kb));
        let rated = apps.iter().filter(|a| a.size_kb != 0).count();
        let folders = &disk.items.folders;
        let bytes = folders
            .iter()
            .fold(0u64, |sum, b| sum.saturating_add(b.bytes));
        let totals = disk.totals.as_ref();
        let gained = totals
            .filter(|t| t.measurements > 0)
            .map_or_else(|| "—".into(), |v| human_bytes(v.gained));
        let deleted = totals.map_or_else(
            || tr("Unknown"),
            |v| {
                format!(
                    "{}  ·  {}",
                    tr("Permanently deleted"),
                    human_bytes(v.purged)
                )
            },
        );
        let mut review = false;
        let mut selected = None;
        ScrollArea::vertical().id_salt("dashboard").show(ui,|ui|{
            if !self.catalog.warnings.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(tr("Some app details could not be read.")).color(danger()));
                    if ui.small_button(tr("Show details")).clicked() {
                        self.dialog = Some(Dialog::InventoryWarnings);
                    }
                });
            }
            ui.columns(3,|cols|{
                metric(&mut cols[0],"Installed apps",reported(total),
                    format!("{}  ·  {rated} / {}",tr("Reported size"),apps.len()),ink());
                metric(&mut cols[1],"In Recovery",human_bytes(bytes),
                    format!("{}  ·  {}",tr("Metadata checked"),folders.len()),accent());
                metric(&mut cols[2],"Free space gained",gained,deleted,green());
            });
            ui.add_space(4.);
            card().inner_margin(Margin::symmetric(18,14)).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui|{
                    heading(ui,"Disk space",17.);
                    if let Some(d)=disk.drive {
                        note(ui,format!("{}  ·  {} / {}",tr("Available on disk"),human_bytes(d.available),human_bytes(d.total)));
                    } else {note(ui,"Unknown")}
                });
                if let Some(d)=disk.drive {
                    let row=row_rect(ui,12.);
                    track(ui,row.shrink2(vec2(0.,1.)),d.available as f32/d.total as f32,green());
                }
                note(ui,"Moving folders into Recovery does not free disk space.");
                if let Some(t)=totals {
                    if t.deletions==0 {note(ui,"No permanent deletions recorded yet.");}
                    else {note(ui,"Measured after successful deletions. Other disk activity can affect the change.");}
                }
                if disk.incomplete || totals.is_some_and(|t| t.measurements<t.deletions) {
                    note(ui,"Some disk measurements are unavailable.");
                }
                if !disk.items.warnings.is_empty() {
                    note(ui,"Some backups need attention. Open Recovery to review warnings.");
                }
                reminder(ui,&disk.items,self.prefs.reminder_days);
                ui.horizontal_wrapped(|ui|{
                    review=button(ui,"Review backups",false).clicked();
                    note(ui,format!("{}  ·  {}",tr("Registry backups"),disk.items.registry.len()));
                });
            });
            ui.add_space(4.);
            largest(ui,apps,&mut self.nav.top_count,&mut selected);
        });
        if let Some(p) = selected {
            self.dialog = Some(crate::Dialog::Details(p));
        }
        if review {
            self.recovery_query.clear();
            self.page = Page::Recovery;
            if !cfg!(feature = "preview") {
                self.start(ctx, Job::Recovery);
            }
        }
    }
}
