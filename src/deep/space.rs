//! Opt-in, metadata-only usage analysis. No cleanup operations are available here.
use super::{
    Progress, engine,
    files::{self, Area, Stats},
    rules,
};
use crate::{
    inventory::{self, Program},
    model::{AppSearch, human_bytes, reported},
    style::*,
};
use egui::{RichText, Ui};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::Ordering::Relaxed,
        mpsc::{self, Receiver},
    },
    time::Duration,
};

#[derive(Default)]
pub(super) struct Distinct(HashSet<(u32, u32, u32)>);
impl Distinct {
    pub(super) fn include(&mut self, path: &Path) -> io::Result<bool> {
        use std::{
            fs::OpenOptions,
            os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        };
        use windows_sys::Win32::Storage::FileSystem::*;
        let file = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the file handle outlives the call, and info is writable.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes
            & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_SYSTEM)
            != 0
            || (info.nFileIndexHigh == 0 && info.nFileIndexLow == 0)
        {
            return Err(io::Error::other("Unverified file identity"));
        }
        Ok(self.0.insert((
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        )))
    }
}

struct Usage {
    app: Program,
    total: Stats,
    paths: Vec<(PathBuf, Stats)>,
    shared: usize,
    skipped: usize,
}
impl Usage {
    fn larger(&self) -> bool {
        let baseline = self.app.size_kb.saturating_mul(1024);
        baseline > 0
            && self.total.bytes > baseline.saturating_add((baseline / 4).max(100 * 1024 * 1024))
    }
    fn categories(&self) -> [(&'static str, u64); 5] {
        let t = &self.total;
        [
            ("Cache", t.cache),
            ("Settings", t.settings),
            ("Possible personal data", t.personal),
            ("Logs", t.logs),
            (
                "Other files",
                t.bytes.saturating_sub(
                    t.cache
                        .saturating_add(t.settings)
                        .saturating_add(t.personal)
                        .saturating_add(t.logs),
                ),
            ),
        ]
    }
    fn show(&self, ui: &mut Ui) {
        let t = &self.total;
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{}  ·  {}",
                tr("Measured size"),
                human_bytes(t.bytes)
            ));
            note(
                ui,
                format!("{}  ·  {}", tr("Reported size"), reported(self.app.size_kb)),
            );
            if self.larger() {
                ui.colored_label(danger(), tr("Above reported size"));
            }
        });
        if t.incomplete || self.skipped > 0 || self.paths.is_empty() {
            note(ui, "Some disk measurements are unavailable.");
        }
        if self.shared > 0 {
            note(
                ui,
                format!("{}  ·  {}", tr("Shared locations excluded"), self.shared),
            );
        }
        if self.paths.is_empty() {
            return;
        }
        let categories = self.categories();
        let mut category = ui
            .data(|d| d.get_temp::<usize>(ui.id().with("category")))
            .filter(|&v| v < 5);
        ui.horizontal_wrapped(|ui| {
            for (i, (name, bytes)) in categories.iter().enumerate() {
                if *bytes == 0 {
                    continue;
                }
                if ui
                    .selectable_label(
                        category == Some(i),
                        format!("{}  {}", tr(name), human_bytes(*bytes)),
                    )
                    .clicked()
                {
                    category = if category == Some(i) { None } else { Some(i) };
                }
            }
        });
        let key = ui.id().with("category");
        ui.data_mut(|d| {
            if let Some(i) = category {
                d.insert_temp(key, i)
            } else {
                d.remove::<usize>(key)
            }
        });
        let whole = category.map_or(t.bytes, |i| categories[i].1);
        for (path, st) in &self.paths {
            let bytes = match category {
                Some(0) => st.cache,
                Some(1) => st.settings,
                Some(2) => st.personal,
                Some(3) => st.logs,
                Some(4) => st
                    .bytes
                    .saturating_sub(st.cache + st.settings + st.personal + st.logs),
                _ => st.bytes,
            };
            if bytes == 0 && category.is_some() {
                continue;
            }
            let title = format!("{}  ·  {}", human_bytes(bytes), path.display());
            ui.add(egui::Label::new(&title).wrap().selectable(true));
            ui.add(
                egui::ProgressBar::new(bytes as f32 / whole.max(1) as f32)
                    .desired_height(7.)
                    .fill(accent()),
            );
        }
        note(
            ui,
            "Logical file sizes. Categories are estimates. These totals do not predict freed space.",
        );
    }
}

fn measure_one(
    app: Program,
    apps: &[Program],
    progress: &Progress,
    index: &mut Option<Distinct>,
) -> Result<Usage, String> {
    let mut skipped = 0;
    let roots = files::roots(&mut skipped);
    let mut candidates = Vec::new();
    if !app.location.is_empty() {
        if let Some(p) = engine::registered_path(&roots, &app.location) {
            candidates.push(p);
        } else {
            skipped += 1;
        }
    }
    let name = crate::cleanup::app_folder(&app.name);
    let mut names = vec![name];
    if let Some(rule) = rules::by_app(name) {
        names.extend(rule.folders.iter().map(String::as_str));
    }
    for (area, base) in &roots {
        if !matches!(area, Area::Data | Area::Programs | Area::Shared) {
            continue;
        }
        for part in &names {
            if !rules::component(part) || part.eq_ignore_ascii_case(&app.publisher) {
                continue;
            }
            candidates.push(base.join(part));
            if rules::component(&app.publisher) {
                candidates.push(base.join(&app.publisher).join(part));
            }
        }
    }
    candidates.sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
    candidates.dedup_by(|a, b| {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    });
    let mut usage = Usage {
        app,
        total: Stats::default(),
        paths: Vec::new(),
        shared: 0,
        skipped,
    };
    for path in candidates {
        progress.check()?;
        if usage.paths.iter().any(|(p, _)| path.starts_with(p)) {
            continue;
        }
        progress.places.fetch_add(1, Relaxed);
        if !engine::owners(&usage.app, &path, apps).is_empty() {
            if crate::cleanup::guard_path(&path).is_ok() {
                usage.shared += 1;
            }
            continue;
        }
        match files::measure_indexed(&path, false, progress, index) {
            Ok(stats) => {
                usage.total.add(&stats);
                usage.paths.push((path, stats));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(_) => usage.skipped += 1,
        }
    }
    usage.paths.sort_by_key(|(_, s)| std::cmp::Reverse(s.bytes));
    Ok(usage)
}
type Output = Result<Vec<Usage>, String>;
#[derive(Default)]
pub(crate) struct Analyzer {
    work: Option<(Arc<Progress>, Receiver<Output>)>,
    usage: Vec<Usage>,
    error: Option<String>,
}
impl Analyzer {
    pub(crate) fn clear(&mut self) {
        if let Some((progress, _)) = self.work.take() {
            progress.stop.store(true, Relaxed);
        }
        self.usage.clear();
        self.error = None;
    }
    fn start(&mut self, ctx: &egui::Context, targets: Vec<Program>) {
        if targets.is_empty() || targets.len() > 12 || cfg!(feature = "preview") {
            return;
        }
        self.clear();
        let p = Arc::new(Progress::default());
        let (tx, rx) = mpsc::channel();
        self.work = Some((p.clone(), rx));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let output = (|| {
                let all = inventory::checked_list()?;
                let mut index = Some(Distinct::default());
                let mut results = Vec::new();
                for app in targets {
                    p.check()?;
                    if !all.contains(&app) {
                        return Err("App details changed. Refresh and try again.".into());
                    }
                    results.push(measure_one(app, &all, &p, &mut index)?);
                }
                p.check()?;
                results.sort_by_key(|r| std::cmp::Reverse(r.total.bytes));
                Ok(results)
            })();
            let _ = tx.send(output);
            ctx.request_repaint();
        });
    }
    fn busy(&mut self, ui: &mut Ui) -> bool {
        if let Some((p, rx)) = &self.work {
            match rx.try_recv() {
                Ok(Ok(data)) => self.usage = data,
                Ok(Err(e)) => self.error = Some(e),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error = Some("Measurement interrupted.".into())
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.horizontal_wrapped(|ui| {
                        ui.spinner();
                        ui.label(format!(
                            "{}  ·  {}",
                            tr("Measuring files"),
                            p.entries.load(Relaxed)
                        ));
                        if ui.button(tr("Cancel scan")).clicked() {
                            p.stop.store(true, Relaxed);
                        }
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(120));
                    return true;
                }
            }
            self.work = None;
        }
        if let Some(e) = &self.error {
            ui.colored_label(danger(), tr(e));
        }
        false
    }
    pub(crate) fn details(&mut self, ui: &mut Ui, app: &Program) {
        ui.push_id(("usage", &app.id), |ui| {
            if !self.busy(ui) {
                if ui
                    .add_enabled(
                        !cfg!(feature = "preview"),
                        egui::Button::new(tr("Measure disk usage")),
                    )
                    .clicked()
                {
                    self.start(ui.ctx(), vec![app.clone()]);
                }
                if let Some(u) = self.usage.iter().find(|u| &u.app == app) {
                    u.show(ui);
                }
            }
        });
    }
    pub(crate) fn dashboard(&mut self, ui: &mut Ui, apps: &[Program], query: &str) {
        let filter = AppSearch::new(query);
        if self.busy(ui) {
            return;
        }
        let matching: Vec<_> = apps
            .iter()
            .filter(|p| filter.rank(p).is_some())
            .take(13)
            .collect();
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    !cfg!(feature = "preview") && (1..=12).contains(&matching.len()),
                    egui::Button::new(tr("Measure matched apps")),
                )
                .clicked()
            {
                self.start(ui.ctx(), matching.into_iter().cloned().collect());
            }
            note(
                ui,
                "Narrow the search to 1–12 apps. Linked files count once per run.",
            );
            if !self.usage.is_empty() && ui.button(tr("Clear results")).clicked() {
                self.clear();
            }
        });
        for u in self.usage.iter().filter(|u| filter.rank(&u.app).is_some()) {
            let text = format!(
                "{}   ·   {}{}",
                u.app.name,
                human_bytes(u.total.bytes),
                if u.larger() {
                    format!("   ·   {}", tr("Above reported size"))
                } else {
                    String::new()
                }
            );
            egui::CollapsingHeader::new(
                RichText::new(text)
                    .color(if u.larger() { danger() } else { accent() })
                    .strong(),
            )
            .id_salt(("size", &u.app.id))
            .show(ui, |ui| u.show(ui));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn measurement_deduplicates_linked_files_and_separates_settings() {
        let root = std::env::temp_dir().join(format!(
            "ul-bytes-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        for name in ["Cache", "settings", "profiles"] {
            std::fs::create_dir(root.join(name)).unwrap();
        }
        std::fs::write(root.join("Cache/a.bin"), [0u8; 10]).unwrap();
        std::fs::hard_link(root.join("Cache/a.bin"), root.join("Cache/b.bin")).unwrap();
        std::fs::write(root.join("settings/options.ini"), [0u8; 7]).unwrap();
        std::fs::write(root.join("profiles/A.sav"), [0u8; 11]).unwrap();
        let mut index = Some(Distinct::default());
        let s = files::measure_indexed(&root, false, &Progress::default(), &mut index).unwrap();
        let again = files::measure_indexed(&root, false, &Progress::default(), &mut index).unwrap();
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(
            (
                s.files,
                s.bytes,
                s.cache,
                s.settings,
                s.personal,
                again.bytes
            ),
            (3, 28, 10, 7, 11, 0)
        );
    }
}
