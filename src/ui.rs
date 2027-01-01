use crate::{
    App, Dialog, Page,
    inventory::{self, Program},
    model::{Job, Scope, Sort, human_bytes, reported},
    style::*,
};
use egui::*;
use std::sync::atomic::Ordering;

mod review;

impl App {
    pub(super) fn draw(&mut self, ctx: &Context) {
        if self.deep.receive() {
            self.scan_stale = self.scan.is_some();
            self.selected.fill(false);
        }
        let busy = self.task.is_some() || self.windows_busy() || self.deep.is_busy();
        self.hotkeys(ctx, !busy && self.dialog.is_none());
        let shortcuts = !busy && self.dialog.is_none() && !self.nav.open;
        let focus = shortcuts && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F));
        if shortcuts && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) {
            self.refresh(ctx);
        }
        let compact = ctx.screen_rect().height() < 550.;
        let width = if ctx.screen_rect().width() < 970. {
            182.
        } else {
            212.
        };
        SidePanel::left("navigation")
            .exact_width(width)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(NAVY)
                    .inner_margin(Margin::symmetric(14, if compact { 12 } else { 24 })),
            )
            .show(ctx, |ui| {
                if busy {
                    ui.disable();
                }
                self.sidebar(ui);
            });
        CentralPanel::default()
            .frame(Frame::new().fill(paper()).inner_margin(Margin::symmetric(
                if width < 190. { 20 } else { 32 },
                if compact { 12 } else { 26 },
            )))
            .show(ctx, |ui| {
                if self.task.is_some() {
                    ui.disable();
                }
                self.top(ui);
                if let Some(message) = self.notice.clone() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(tr(message.as_str())).color(green()).size(14.));
                        if self.page == Page::Leftovers
                            && ui.small_button(tr("View Recovery")).clicked()
                        {
                            self.page = Page::Recovery;
                            self.recovery_query.clear();
                            self.refresh(ctx);
                        }
                        if ui.small_button(tr("Dismiss")).clicked() {
                            self.notice = None;
                        }
                    });
                    ui.add_space(4.);
                }
                match self.page {
                    Page::Installed => self.installed(ui, focus),
                    Page::Leftovers => self.leftovers(ui, focus),
                    Page::Recovery => self.recovery(ui, focus),
                    Page::History => self.activity(ui, focus),
                    Page::Dashboard => self.dashboard(ui, ctx, focus),
                    Page::Windows => self.windows_page(ctx, ui, focus),
                    Page::Monitor => self.monitor_page(ui, focus),
                    Page::Settings => self.settings_page(ui),
                    Page::Deep => {
                        self.guided_preview(ui);
                        self.deep.show(
                            ui,
                            &self.catalog.apps,
                            &self.prefs,
                            self.catalog.warnings.is_empty() && !self.catalog.apps.is_empty(),
                            focus,
                        );
                    }
                    Page::Discover => {
                        if let Some(id) = self.discovery.show(ui, &self.catalog.apps, focus)
                            && let Some(p) = self.catalog.apps.iter().find(|p| p.id == id)
                        {
                            self.dialog = Some(Dialog::Details(p.clone()))
                        }
                    }
                }
            });
        if self.task.is_none() {
            self.dialogs(ctx);
        }
        if !busy && self.dialog.is_none() {
            self.palette(ctx)
        }
        if self.page != Page::Discover {
            self.discovery.cancel_pending();
        }
        self.icons.dispatch(ctx);
        if let Some(task) = &mut self.task {
            Modal::new(Id::new("busy")).frame(card()).show(ctx, |ui| {
                ui.set_width(384.);
                if self.flow.running {
                    heading(ui,format!("{}   {} / {}",tr("Batch uninstall"),self.flow.index,self.flow.total),18.);
                    if let Some(app)=self.flow.selected.first(){
                        ui.add(Label::new(&app.name).truncate()).on_hover_text(&app.name);
                    }
                    ui.add(ProgressBar::new((self.flow.index-1) as f32 / self.flow.total as f32));
                    if self.flow.cancelled {note(ui,"No more uninstallers will start.");}
                    else if !self.flow.queue.is_empty() && button(ui,"Cancel remaining",false).clicked(){
                        self.flow.cancelled=true;
                    }
                }
                if task.wait.is_some(){crate::workflow::timeline(ui,1);}
                let timeout = task.wait.as_ref().is_some_and(|(_, since)| since.elapsed().as_secs() >= 120);
                if timeout { heading(ui,"Still waiting after 2 minutes",18.); }
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.add(Label::new(tr(task.label)).wrap());
                });
                if let Some((stop, since)) = &mut task.wait {
                    note(ui, "Stopping the wait leaves the vendor uninstaller running. You can scan later.");
                    ui.horizontal(|ui| {
                        if timeout && button(ui,"Keep waiting",false).clicked() {
                            *since = std::time::Instant::now();
                        }
                        ui.add_enabled_ui(!stop.load(Ordering::Relaxed), |ui| {
                            if button(ui,"Stop waiting",false).clicked() {
                                self.flow.cancelled=true;
                                stop.store(true, Ordering::Relaxed);
                            }
                        });
                    });
                }
                if task.close_requested {
                    note(ui, "Please close Unlatch again when this operation finishes.");
                }
            });
        }
    }

    pub(crate) fn refresh(&mut self, ctx: &Context) {
        let job = match self.page {
            Page::Installed => Job::Refresh,
            Page::Recovery => Job::Recovery,
            Page::History => Job::History,
            Page::Windows => return self.windows_refresh(ctx),
            Page::Dashboard => Job::RecoveryTool(crate::recovery_tools::Action::Dashboard),
            Page::Monitor => Job::Extra(self.extras.monitor_refresh()),
            Page::Discover => return self.discovery.refresh(ctx, &self.catalog.apps),
            Page::Settings | Page::Deep => return,
            Page::Leftovers => {
                if self.target.trim().is_empty() {
                    return;
                }
                let Some(app) = self.scan_target() else {
                    return;
                };
                Job::Scan(app)
            }
        };
        self.start(ctx, job);
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let brand = row_rect(ui, 44.);
        let p = ui.painter();
        p.image(
            self.logo.id(),
            Rect::from_center_size(brand.left_center() + vec2(28., 0.), vec2(42., 42.)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            WHITE,
        );
        p.text(
            brand.left_center() + vec2(59., -1.),
            Align2::LEFT_CENTER,
            "Unlatch",
            bold(23.),
            WHITE,
        );
        ui.add_space(if ui.available_height() > 500. {
            16.
        } else {
            2.
        });
        let label = row_rect(ui, 20.);
        ui.painter().text(
            label.left_center() + vec2(14., 0.),
            Align2::LEFT_CENTER,
            tr("MANAGE"),
            bold(11.),
            Color32::from_rgb(144, 155, 186),
        );
        let key = press(ui, inset(label, label.width() - 74., 70.), "palette");
        ui.painter().text(
            label.right_center() - vec2(10., 0.),
            Align2::RIGHT_CENTER,
            "Ctrl + K",
            bold(12.),
            if key.hovered() || key.has_focus() {
                WHITE
            } else {
                LILAC
            },
        );
        if key.on_hover_text(tr("Find a command")).clicked() {
            self.nav.start();
        }
        let row_h =
            ((ui.available_height() - 54.) / 10. - ui.spacing().item_spacing.y).clamp(21., 44.);
        for (i, (page, symbol, label)) in [
            (Page::Installed, "\u{e71d}", "Installed apps"),
            (Page::Leftovers, "\u{e721}", "Leftover scan"),
            (Page::Deep, "\u{e9d9}", "Deep scan"),
            (Page::Recovery, "\u{e81c}", "Recovery"),
            (Page::History, "\u{e823}", "History"),
            (Page::Dashboard, "\u{e9d2}", "Disk usage"),
            (Page::Windows, "\u{e8a9}", "Windows tools"),
            (Page::Discover, "\u{e7b8}", "Explore"),
            (Page::Monitor, "\u{e9f9}", "Install monitor"),
            (Page::Settings, "\u{e713}", "Settings"),
        ]
        .into_iter()
        .enumerate()
        {
            let rect = row_rect(ui, row_h);
            let response = press(ui, rect, ("page", i));
            response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), tr(label))
            });
            let active = self.page == page;
            let p = ui.painter();
            if active || response.hovered() || response.has_focus() {
                p.rect_filled(rect, 8, if active { NAV_ACTIVE } else { NAV_HOVER });
                if active {
                    let amount =
                        ui.ctx()
                            .animate_bool_with_time(response.id.with("active"), true, 0.13);
                    p.rect_filled(
                        Rect::from_center_size(
                            rect.left_center() + vec2(2., 0.),
                            vec2(3., (row_h - 14.).max(8.) * amount),
                        ),
                        2,
                        LILAC,
                    );
                }
            }
            let center = rect.left_center();
            icon(
                p,
                center + vec2(24., 0.),
                symbol,
                17.,
                if active { LILAC } else { NAV_TEXT },
            );
            p.text(
                center + vec2(45., 0.),
                Align2::LEFT_CENTER,
                tr(label),
                bold(14.),
                if active { WHITE } else { NAV_TEXT },
            );
            if page == Page::Monitor && self.live.running() {
                // The timeline isn't drawn on other pages, but the indicator
                // must still reflect changes to the live watchers.
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
                let status = if self.live.healthy() {
                    Color32::from_rgb(77, 220, 170)
                } else {
                    Color32::from_rgb(255, 193, 94)
                };
                p.circle_filled(rect.right_center() - vec2(9., 0.), 4., status);
            }
            if response.clicked() {
                self.page = page;
                self.notice = None;
                if matches!(
                    page,
                    Page::Recovery | Page::History | Page::Dashboard | Page::Monitor
                ) || (page == Page::Leftovers && self.scan_stale)
                {
                    self.refresh_on_navigation(ui.ctx());
                }
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let about = row_rect(ui, 40.);
            let response = press(ui, about, "about");
            if response.hovered() || response.has_focus() {
                ui.painter().rect_filled(about, 8, NAV_HOVER);
            }
            icon(
                ui.painter(),
                about.left_center() + vec2(24., 0.),
                "\u{e946}",
                17.,
                NAV_TEXT,
            );
            ui.painter().text(
                about.left_center() + vec2(45., 0.),
                Align2::LEFT_CENTER,
                tr("About"),
                bold(14.),
                NAV_TEXT,
            );
            ui.painter().text(
                about.right_center() - vec2(12., 0.),
                Align2::RIGHT_CENTER,
                concat!("v", env!("CARGO_PKG_VERSION")),
                FontId::proportional(12.),
                NAV_TEXT,
            );
            if response.clicked() {
                self.dialog = Some(Dialog::About);
            }
            let rule = row_rect(ui, 1.);
            ui.painter().rect_filled(rule, 0, NAV_HOVER);
        });
    }

    fn top(&mut self, ui: &mut Ui) {
        let (title, detail) = match self.page {
            Page::Installed => {
                let c = &self.catalog;
                let count = if c.rows.len() == c.apps.len() {
                    format!("{} {}", c.rows.len(), tr("apps"))
                } else {
                    format!(
                        "{} {} {} {}",
                        c.rows.len(),
                        tr("of"),
                        c.apps.len(),
                        tr("apps")
                    )
                };
                let prefix = if c.warnings.is_empty() {
                    ""
                } else {
                    "Partial list    ·    "
                };
                (
                    "Installed apps",
                    format!(
                        "{}{count}    ·    {} {}",
                        tr(prefix),
                        reported(c.total_kb),
                        tr("reported size")
                    ),
                )
            }
            Page::Leftovers => (
                "Leftover scan",
                "Check for folders and registry keys left after an uninstall.".into(),
            ),
            Page::Recovery => (
                "Recovery",
                "Manage quarantined folders and registry backups.".into(),
            ),
            Page::History => (
                "Cleanup history",
                "Recent actions encrypted for this Windows account.".into(),
            ),
            Page::Dashboard => ("Disk usage", "Installed apps and recovery storage.".into()),
            Page::Windows => (
                "Windows tools",
                "Store apps, signatures and system protection.".into(),
            ),
            Page::Monitor => (
                "Install monitor",
                "Watch changes live or compare local snapshots.".into(),
            ),
            Page::Deep => (
                "Deep scan",
                "Review ownership, shared files and potential cleanup.".into(),
            ),
            Page::Discover => (
                "Explore",
                "Startup, extensions, portable apps and package managers.".into(),
            ),
            Page::Settings => (
                "Settings",
                "Appearance, preferences and inventory exports.".into(),
            ),
        };
        let header = row_rect(ui, 62.);
        let p = &ui.painter().clone();
        p.text(header.min, Align2::LEFT_TOP, tr(title), bold(29.), ink());
        let reserved = if self.page == Page::Installed {
            if header.width() > 700. { 394. } else { 268. }
        } else if matches!(
            self.page,
            Page::Deep | Page::Discover | Page::Leftovers | Page::Settings
        ) {
            0.
        } else {
            120.
        };
        p.with_clip_rect(inset(header, 0., header.width() - reserved))
            .text(
                header.left_bottom(),
                Align2::LEFT_BOTTOM,
                tr(&detail),
                FontId::proportional(14.),
                muted(),
            );
        if self.page == Page::Installed {
            if header.width() > 700. {
                self.view_controls(ui, header);
            }
            let rect =
                Rect::from_center_size(header.right_center() - vec2(191., 1.), vec2(138., 38.));
            let r = press(ui, rect, "batch")
                .on_hover_text(tr("Select several apps to uninstall in order."));
            outlined(p, rect, r.hovered() || r.has_focus());
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                tr(if self.flow.selecting {
                    "Exit batch"
                } else {
                    "Batch uninstall"
                }),
                bold(13.),
                accent(),
            );
            if r.clicked() {
                self.flow.selecting = !self.flow.selecting;
                self.flow.selected.clear();
                self.flow.quiet = false;
            }
        }
        if !matches!(
            self.page,
            Page::Leftovers | Page::Settings | Page::Deep | Page::Discover
        ) {
            let rect =
                Rect::from_center_size(header.right_center() - vec2(56., 1.), vec2(112., 38.));
            let r = press(ui, rect, "refresh").on_hover_text(tr("Refresh list  ·  F5"));
            outlined(p, rect, r.hovered() || r.has_focus());
            icon(
                p,
                rect.left_center() + vec2(22., 0.),
                "\u{e72c}",
                15.,
                ink(),
            );
            p.text(
                rect.left_center() + vec2(40., 0.),
                Align2::LEFT_CENTER,
                tr("Refresh"),
                bold(14.),
                ink(),
            );
            if r.clicked() {
                self.refresh(ui.ctx());
            }
        }
        ui.add_space(16.);
    }

    fn installed(&mut self, ui: &mut Ui, focus: bool) {
        self.pending_bar(ui);
        if ui.available_width() <= 700. {
            self.view_row(ui);
        }
        if self.flow.selecting {
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("{}   {}", tr("Selected"), self.flow.selected.len()));
                ui.add_enabled_ui(!self.flow.selected.is_empty(), |ui| {
                    if button(ui, "Review queue", true).clicked() {
                        self.flow.quiet = false;
                        self.dialog = Some(Dialog::Batch)
                    }
                    if button(ui, "Clear selection", false).clicked() {
                        self.flow.selected.clear()
                    }
                });
            });
            ui.add_space(6.);
        }
        if !self.catalog.warnings.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr("Some app details could not be read.")).color(danger()));
                if ui.small_button(tr("Show details")).clicked() {
                    self.dialog = Some(Dialog::InventoryWarnings);
                }
                if ui.small_button(tr("Retry")).clicked() {
                    self.refresh(ui.ctx());
                }
            });
            ui.add_space(5.);
        }
        let controls = row_rect(ui, 42.);
        let filters = inset(controls, controls.width() - 272., 272.);
        let c = &mut self.catalog;
        let mut changed = search_input(
            ui,
            inset(controls, 0., controls.width() - 285.),
            &mut c.search,
            if controls.width() < 730. {
                "Search apps"
            } else {
                "Search apps or publishers"
            },
            focus,
        )
        .on_hover_text(search_hint())
        .changed();
        ui.painter()
            .rect(filters, 8, surface(), (1., edge()), StrokeKind::Inside);
        for (i, (scope, label, x, w)) in [
            (Scope::All, "All apps", 4., 78.),
            (Scope::Personal, "Per-user", 82., 80.),
            (Scope::Machine, "System-wide", 162., 106.),
        ]
        .into_iter()
        .enumerate()
        {
            let segment = inset(filters, x, w).shrink2(vec2(0., 4.));
            let r = press(ui, segment, ("filter", i));
            if r.clicked() && c.scope != scope {
                c.scope = scope;
                changed = true;
            }
            let active = c.scope == scope;
            if active || r.hovered() || r.has_focus() {
                ui.painter()
                    .rect_filled(segment, 6, if active { pale() } else { paper() });
            }
            ui.painter().text(
                segment.center(),
                Align2::CENTER_CENTER,
                tr(label),
                bold(13.),
                if active { accent() } else { muted() },
            );
        }
        if changed {
            c.filter();
            self.reset_scroll = true;
        }
        ui.add_space(9.);
        if c.rows.is_empty() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.add_space(16.);
                    heading(
                        ui,
                        if !c.warnings.is_empty() {
                            "No matches in the available entries."
                        } else if c.apps.is_empty() {
                            "No desktop apps found"
                        } else {
                            "No apps match your search and filter."
                        },
                        16.,
                    );
                    if c.scope != Scope::All || !c.search.is_empty() {
                        if quick_filters(ui, &mut c.search) {
                            c.filter();
                            self.reset_scroll = true;
                        }
                        if button(ui, "Clear search and filters", false).clicked() {
                            c.search.clear();
                            c.scope = Scope::All;
                            c.filter();
                            self.reset_scroll = true;
                        }
                    } else {
                        note(ui, "Press F5 to read installed apps again.");
                    }
                    ui.add_space(16.);
                });
            });
            return;
        }
        if self.nav.view == crate::navigator::View::Grid && !self.flow.selecting {
            ui.horizontal_wrapped(|ui| {
                for (order, label) in [
                    (Sort::Name, "Application"),
                    (Sort::Installed, "Installed"),
                    (Sort::Size, "Size"),
                ] {
                    let active = c.sort == order;
                    let mut text = tr(label);
                    if active {
                        text.push_str(if c.descending { " ↓" } else { " ↑" });
                    }
                    if ui.selectable_label(active, text).clicked() {
                        c.sort_by(order);
                        self.reset_scroll = true;
                    }
                }
                if quick_filters(ui, &mut c.search) {
                    c.filter();
                    self.reset_scroll = true;
                }
            });
            ui.add_space(5.);
            self.grid(ui);
            return;
        }
        let body = ui.available_rect_before_wrap();
        ui.painter()
            .rect(body, 12, surface(), (1., edge()), StrokeKind::Inside);
        let width = body.width() - 16.;
        let names = width - if width > 715. { 470. } else { 344. };
        let version = if width > 715. { 126. } else { 0. };
        let date = names + version;
        let size = date + 122.;
        let to_action = size + 94.;
        let bar = row_rect(ui, 42.);
        let mut sort = None;
        for (i, (start, length, title, order)) in [
            (0., names, "Application", Some(Sort::Name)),
            (names, version, "Version", None),
            (date, 122., "Installed", Some(Sort::Installed)),
            (size, 94., "Size", Some(Sort::Size)),
        ]
        .into_iter()
        .enumerate()
        {
            if length == 0. {
                continue;
            }
            let col = inset(bar, start, length);
            let pos = col.left_center() + vec2(if i == 0 { 20. } else { 0. }, 0.);
            let active = order == Some(c.sort);
            let color = if active { accent() } else { muted() };
            let label = ui
                .painter()
                .text(pos, Align2::LEFT_CENTER, tr(title), bold(13.), color);
            if order.is_some() {
                let r = press(ui, col, ("sort", i));
                if r.clicked() {
                    sort = order;
                }
                if active || r.hovered() || r.has_focus() {
                    icon(
                        ui.painter(),
                        label.right_center() + vec2(13., 0.),
                        if active && c.descending {
                            "\u{e74b}"
                        } else {
                            "\u{e74a}"
                        },
                        11.,
                        color,
                    );
                }
            }
        }
        let mut menu = ui.new_child(
            UiBuilder::new()
                .max_rect(inset(bar, to_action + 8., 125.))
                .layout(Layout::left_to_right(Align::Center)),
        );
        if quick_filters(&mut menu, &mut c.search) {
            c.filter();
            self.reset_scroll = true;
        }
        if let Some(order) = sort {
            c.sort_by(order);
            self.reset_scroll = true;
        }
        ui.painter()
            .hline(bar.x_range().shrink(1.), bar.bottom(), (1., edge()));
        let area = Rect::from_min_max(bar.left_bottom() + vec2(1., 1.), body.max - vec2(1., 6.));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(area));
        inner.spacing_mut().item_spacing.y = 0.;
        let mut scroll = ScrollArea::vertical()
            .id_salt("apps")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reset_scroll) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let mut inspect = None;
        let mut lock = None;
        let dense = self.nav.view == crate::navigator::View::Compact;
        let height = if dense { 42. } else { 66. };
        scroll.show_rows(&mut inner, height, c.rows.len(), |ui, range| {
            for i in range {
                let app = &c.apps[c.rows[i]];
                let row = row_rect(ui, height);
                let info = press(ui, inset(row, 0., to_action), ("info", &app.id))
                    .on_hover_text(format!("{}  ·  {}", app.name, tr("View details")));
                info.widget_info(|| {
                    WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), &app.name)
                });
                let uninstall = Rect::from_center_size(
                    row.left_center() + vec2(to_action + 72., 0.),
                    vec2(95., 32.),
                );
                let locked = self.prefs.protected(app);
                let selected = self.flow.selected.iter().position(|p| p == app);
                let action_label = if locked {
                    "Protected"
                } else if self.flow.selecting {
                    if selected.is_some() {
                        "Selected"
                    } else {
                        "Select"
                    }
                } else {
                    "Uninstall"
                };
                let action = press(ui, uninstall, ("uninstall", &app.id));
                action.widget_info(|| {
                    WidgetInfo::labeled(
                        WidgetType::Button,
                        ui.is_enabled(),
                        format!("{} {}", tr(action_label), app.name),
                    )
                });
                info.context_menu(|ui| {
                    if ui.button(tr("Simulate cleanup")).clicked() {
                        self.deep.select(app);
                        self.page = Page::Deep;
                        self.notice = None;
                        ui.close_menu();
                    }
                    if ui.button(tr("Properties")).clicked() {
                        self.dialog = Some(Dialog::Details(app.clone()));
                        ui.close_menu();
                    }
                    if ui.button(tr("Signature and repair")).clicked() {
                        inspect = Some(app.clone());
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.add_enabled_ui(!app.location.is_empty(), |ui| {
                        if ui.button(tr("Open folder")).clicked() {
                            let path = std::path::Path::new(&app.location);
                            if let Err(e) = crate::cleanup::show_storage_folder(path) {
                                self.dialog = Some(Dialog::Error(e));
                            }
                            ui.close_menu();
                        }
                        if ui.button(tr("Copy path")).clicked() {
                            ui.ctx().copy_text(app.location.clone());
                            ui.close_menu()
                        }
                    });
                    ui.separator();
                    if ui
                        .button(tr(if locked { "Unlock app" } else { "Protect app" }))
                        .clicked()
                    {
                        lock = Some(app.id.clone());
                        ui.close_menu()
                    }
                });
                let p = ui.painter();
                if info.hovered() || action.hovered() || info.has_focus() {
                    p.rect_filled(row, 0, hover_fill());
                }
                if i != 0 {
                    p.hline(row.x_range().shrink(14.), row.top(), (1., divider()));
                }
                let artwork =
                    Rect::from_center_size(row.left_center() + vec2(35., 0.), vec2(32., 32.));
                if ui.is_rect_visible(artwork) {
                    tile(p, artwork, self.icons.get(&app.icon), &app.name);
                }
                let label = inset(row, 65., names - 81.);
                text_line(
                    p,
                    label.translate(vec2(0., if dense { 0. } else { -10. })),
                    &app.name,
                    bold(15.),
                    ink(),
                );
                if !dense {
                    let unknown;
                    let publisher = if app.publisher.is_empty() {
                        unknown = tr("Unknown publisher");
                        &unknown
                    } else {
                        &app.publisher
                    };
                    text_line(
                        p,
                        label.translate(vec2(0., 11.)),
                        publisher,
                        FontId::proportional(13.),
                        muted(),
                    );
                }
                if let Some(ok) = self.nav.verified.get(&app.id) {
                    let area = Rect::from_center_size(label.right_center(), vec2(14., 14.));
                    icon(
                        p,
                        area.center(),
                        if *ok { "\u{e73e}" } else { "\u{e7ba}" },
                        14.,
                        if *ok { green() } else { danger() },
                    );
                    ui.interact(area, info.id.with("signature"), Sense::hover())
                        .on_hover_text(tr(if *ok {
                            "Uninstaller signature valid at last check"
                        } else {
                            "Unverified uninstaller"
                        }));
                }
                for (x, w, val) in [
                    (names, version, &app.version),
                    (date, 122., &app.installed),
                    (size, 94., &reported(app.size_kb)),
                ] {
                    if w > 0. {
                        text_line(
                            p,
                            inset(row, x, w - 12.),
                            if val.is_empty() { "—" } else { val },
                            FontId::proportional(14.),
                            muted(),
                        );
                    }
                }
                let hover = action.hovered() || action.has_focus();
                outlined(p, uninstall, hover);
                p.text(
                    uninstall.center(),
                    Align2::CENTER_CENTER,
                    tr(action_label),
                    bold(13.),
                    if locked {
                        muted()
                    } else if selected.is_some() {
                        green()
                    } else if hover {
                        accent()
                    } else {
                        ink()
                    },
                );
                if info.clicked() {
                    self.dialog = Some(Dialog::Details(app.clone()));
                }
                if action.clicked() && locked {
                    self.dialog = Some(Dialog::Details(app.clone()));
                } else if action.clicked() && self.flow.selecting {
                    if let Some(i) = selected {
                        self.flow.selected.remove(i);
                    } else {
                        self.flow.selected.push(app.clone())
                    }
                } else if action.clicked() {
                    self.dialog = Some(Dialog::Uninstall(app.clone()));
                }
            }
        });
        if let Some(p) = inspect {
            self.inspect_program(ui.ctx(), p)
        }
        if let Some(id) = lock {
            self.toggle_lock(&id)
        }
    }
}

/// Keep shortcuts in the visible query, so the same search works when copied
/// into the command palette. Scope, current sort and quoted terms survive.
fn quick_filters(ui: &mut Ui, search: &mut String) -> bool {
    let mut changed = false;
    ui.menu_button(tr("Filters"), |ui| {
        for (label, token) in [
            ("1 GB or larger", "size:>=1GB"),
            ("Unknown size", "size:unknown"),
            ("Unknown publisher", "missing:publisher"),
            ("Missing version", "missing:version"),
            ("Missing install path", "missing:path"),
            ("Missing install date", "missing:date"),
        ] {
            let (enabled, next) = filter_query(search, token);
            let can_update =
                next.chars().count() <= 200 && search.matches('"').count().is_multiple_of(2);
            let response = ui
                .add_enabled(can_update, SelectableLabel::new(enabled, tr(label)))
                .on_hover_text(token);
            if response.clicked() {
                *search = next;
                changed = true;
                ui.close_menu();
                break;
            }
        }
    });
    changed
}

fn filter_query(text: &str, token: &'static str) -> (bool, String) {
    let mut enabled = false;
    let mut words: Vec<_> = crate::model::AppSearch::words(text)
        .filter(|word| {
            let same = word.eq_ignore_ascii_case(token);
            enabled |= same;
            !same
        })
        .collect();
    if !enabled {
        if token.starts_with("size:") {
            words.retain(|s| {
                !s.eq_ignore_ascii_case("size:unknown")
                    && !s.eq_ignore_ascii_case("size:>=1GB")
                    && !s.eq_ignore_ascii_case("missing:size")
            });
        }
        words.push(token);
    }
    (enabled, words.join(" "))
}
