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

fn largest(
    ui: &mut Ui,
    apps: &[Program],
    count: &mut usize,
    selected: &mut Option<Program>,
    query: &str,
) -> bool {
    if *count == 0 {
        *count = 4;
    }
    let search = crate::model::AppSearch::new(query);
    let mut ranked: Vec<_> = apps.iter().filter(|a| search.rank(a).is_some()).collect();
    let found = ranked.len();
    ranked.retain(|a| a.size_kb > 0);
    let mut open = false;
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
            if !query.trim().is_empty() {
                let sum = ranked
                    .iter()
                    .fold(0u64, |sum, a| sum.saturating_add(a.size_kb));
                ui.horizontal_wrapped(|ui| {
                    note(
                        ui,
                        format!(
                            "{}  ·  {} / {found}  ·  {}",
                            tr("Matches with a reported size"),
                            ranked.len(),
                            reported(sum)
                        ),
                    );
                    if found > 0 {
                        open = ui.small_button(tr("Show all matching apps")).clicked();
                    }
                });
            }
            let Some(first) = ranked.first() else {
                if query.trim().is_empty() {
                    note(ui, "No installed apps reported a size.");
                }
                return;
            };
            for app in ranked.iter().take(*count) {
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
                let response = press(ui, row, ("largest", &app.id))
                    .on_hover_text(format!("{}  ·  {}", app.name, app.publisher));
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &app.name)
                });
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
    open
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Slice {
    label: String,
    bytes: u64,
    caches: u64,
}

fn recovery_sizes(items: &[cleanup::Backup]) -> Vec<Slice> {
    let mut sizes = BTreeMap::<String, Slice>::new();
    for b in items {
        let label = cleanup::app_folder(&b.app);
        let entry = sizes.entry(label.to_lowercase()).or_insert_with(|| Slice {
            label: label.to_owned(),
            bytes: 0,
            caches: 0,
        });
        entry.bytes = entry.bytes.saturating_add(b.bytes);
    }
    sizes.into_values().collect()
}

fn scan_sizes(items: &[cleanup::Finding]) -> Vec<Slice> {
    // The parent already includes its direct caches. A cache is a segment,
    // never additional disk usage or a promise of reclaimable space.
    items
        .iter()
        .map(|f| Slice {
            label: f.path.to_string_lossy().into_owned(),
            bytes: f.bytes,
            caches: f
                .caches
                .iter()
                .fold(0u64, |n, c| n.saturating_add(c.bytes))
                .min(f.bytes),
        })
        .collect()
}

fn filter_rows(rows: &mut Vec<Slice>, query: &str) {
    let needle = search_query(query);
    if !needle.is_empty() {
        rows.retain(|r| r.label.to_lowercase().replace('/', "\\").contains(&needle));
    }
}

fn breakdown(
    ui: &mut Ui,
    mut rows: Vec<Slice>,
    scan: bool,
    query: &str,
    reset: bool,
) -> Option<String> {
    let mut pick = None;
    filter_rows(&mut rows, query);
    rows.sort_by_key(|v| std::cmp::Reverse(v.bytes));
    let sum = rows.iter().fold(0u64, |n, r| n.saturating_add(r.bytes));
    let largest = rows.first().map_or(0, |v| v.bytes).max(1) as f32;
    card()
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                heading(
                    ui,
                    if scan {
                        "Scanned folders"
                    } else {
                        "Recovery by app"
                    },
                    17.,
                );
                ui.label(
                    RichText::new(human_bytes(sum))
                        .font(bold(17.))
                        .color(accent()),
                );
                if scan {
                    ui.colored_label(green(), tr("Included caches"));
                }
                if !query.trim().is_empty() {
                    note(ui, format!("{}  ·  {}", tr("Matching groups"), rows.len()));
                }
            });
            if rows.is_empty() {
                note(
                    ui,
                    if !query.trim().is_empty() {
                        "No matching items."
                    } else if scan {
                        "No folder matches in this scan."
                    } else {
                        "No quarantined folders."
                    },
                );
                return;
            }
            note(
                ui,
                if scan {
                    "Select a row to review the scan. Green shows caches inside each folder."
                } else {
                    "Select an app to review its backups. Folder sizes exclude registry backups."
                },
            );
            let mut scroll = ScrollArea::vertical()
                .id_salt(("breakdown", scan))
                .max_height(238.);
            if reset {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show_rows(ui, 30., rows.len(), |ui, range| {
                for i in range {
                    let slice = &rows[i];
                    let row = row_rect(ui, 30.);
                    let width = row.width();
                    let w = width * 0.39;
                    let response = press(ui, row, ("usage", scan, &slice.label));
                    response.widget_info(|| {
                        egui::WidgetInfo::labeled(
                            egui::WidgetType::Button,
                            ui.is_enabled(),
                            &slice.label,
                        )
                    });
                    if response.hovered() || response.has_focus() {
                        ui.painter().rect_filled(row, 5, pale());
                    }
                    let detail = if scan {
                        format!(
                            "{}\n{}  ·  {}",
                            slice.label,
                            tr("Included caches"),
                            human_bytes(slice.caches)
                        )
                    } else {
                        slice.label.clone()
                    };
                    if response.on_hover_text(detail).clicked() {
                        pick = Some(slice.label.clone());
                    }
                    let display = if scan {
                        super::files::path_label(ui, &slice.label, w - 10.)
                    } else {
                        std::borrow::Cow::Borrowed(slice.label.as_str())
                    };
                    text_line(
                        ui.painter(),
                        inset(row, 4., w - 10.),
                        &display,
                        FontId::proportional(14.),
                        ink(),
                    );
                    let mut bar = inset(row, w, (width - w - 124.).max(2.));
                    bar = bar.shrink2(vec2(0., 10.));
                    track(ui, bar, slice.bytes as f32 / largest, accent());
                    if slice.caches > 0 {
                        bar.set_width(bar.width() * slice.caches as f32 / largest);
                        ui.painter().rect_filled(bar, 5, green());
                    }
                    let pct = 100. * slice.bytes as f64 / sum.max(1) as f64;
                    ui.painter().text(
                        row.right_center() - vec2(4., 0.),
                        Align2::RIGHT_CENTER,
                        format!("{}   {pct:.0}%", human_bytes(slice.bytes)),
                        bold(13.),
                        ink(),
                    );
                }
            });
        });
    pick
}

impl App {
    pub(crate) fn dashboard(&mut self, ui: &mut Ui, ctx: &Context, focus: bool) {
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
        let mut review = None;
        let mut see_scan = false;
        let mut selected = None;
        let mut open_matches = false;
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
                    if button(ui,"Review backups",false).clicked() {review=Some(String::new());}
                    note(ui,format!("{}  ·  {}",tr("Registry backups"),disk.items.registry.len()));
                });
            });
            ui.add_space(4.);
            ui.horizontal_wrapped(|ui| {
                for (i,name) in ["Installed apps","Recovery by app","Last leftover scan"].iter().enumerate() {
                    ui.selectable_value(&mut self.nav.storage_view, i, tr(name));
                }
            });
            let view = self.nav.storage_view;
            let query = &mut self.nav.storage_queries[view];
            let hint = ["Search apps or publishers", "Search apps", "Search folders"][view];
            let bar = row_rect(ui, 38.);
            let search = ui.push_id(("disk-filter", view), |ui| search_input(ui, bar, query, hint, focus)).inner;
            let reset = search.changed();
            if focus { search.scroll_to_me(Some(egui::Align::Center)); }
            if view == 0 { search.on_hover_text(search_hint()); }
            match view {
                1 => if let Some(name) = breakdown(ui,recovery_sizes(folders),false,query,reset) {review=Some(format!("app:\"{name}\""));},
                2 if self.scan_stale => {
                    note(ui,"Refresh the leftover scan to update these sizes.");
                    see_scan = button(ui,"Leftover scan",false).clicked();
                },
                2 => {
                    if let Some(report)=&self.scan {
                        ui.label(RichText::new(&report.app.name).strong());
                        if report.blocked.is_some() || !report.warnings.is_empty() {
                            note(ui, "Some disk measurements are unavailable.");
                        }
                        see_scan = breakdown(ui,scan_sizes(&report.found),true,query,reset).is_some();
                    } else {
                        note(ui,"Run a leftover scan to see folder sizes here.");
                    }
                    see_scan |= button(ui,"Leftover scan",false).clicked();
                },
                _ => {
                    self.space.dashboard(ui,apps,query);
                    open_matches = largest(ui,apps,&mut self.nav.top_count,&mut selected,query);
                },
            }
        });
        if open_matches {
            self.catalog.show_matches(&self.nav.storage_queries[0]);
            self.page = Page::Installed;
            self.notice = None;
            self.reset_scroll = true;
        }
        if let Some(p) = selected {
            self.dialog = Some(crate::Dialog::Details(p));
        }
        if see_scan {
            self.page = Page::Leftovers;
            if self.scan_stale && !cfg!(feature = "preview") {
                self.refresh_on_navigation(ctx);
            }
        }
        if let Some(query) = review {
            self.recovery_tools.reset_filter();
            self.recovery_query = query;
            self.page = Page::Recovery;
            if !cfg!(feature = "preview") {
                self.start(ctx, Job::Recovery);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_search_accepts_copied_paths_and_keeps_cache_sizes_with_their_parent() {
        let mut a = cleanup::sample_finding();
        a.path = r"C:\Apps\My App".into();
        a.bytes = 4096;
        let mut b = a.clone();
        b.path = r"C:\Apps\Other".into();
        b.bytes = 256;
        a.caches.push(b.clone());
        let mut groups = scan_sizes(&[a, b]);
        filter_rows(&mut groups, r#" "C:/APPS/My App" "#);
        assert_eq!(groups.len(), 1);
        assert_eq!((groups[0].bytes, groups[0].caches), (4096, 256));
    }

    #[test]
    fn disk_groups_backups_without_summing_nested_caches_twice() {
        let mut a = cleanup::sample_backup();
        a.bytes = 512;
        let mut b = a.clone();
        b.app = "ALPINE STUDIO (x64)".into();
        b.bytes = 256;
        let parts = recovery_sizes(&[a, b]);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].label, "Alpine Studio");
        assert_eq!(parts[0].bytes, 768);
        let mut parent = cleanup::sample_finding();
        parent.bytes = 512;
        let mut cache = parent.clone();
        cache.bytes = 128;
        parent.caches.push(cache);
        let rows = scan_sizes(&[parent]);
        assert_eq!((rows[0].bytes, rows[0].caches), (512, 128));
    }
}
