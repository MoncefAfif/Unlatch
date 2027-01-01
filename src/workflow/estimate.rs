//! Optional pre-uninstall measurement. No commands or move permissions leave
//! the queue. The vendor may remove or modify these folders before the scan.
use super::*;
use crate::{
    cleanup,
    model::{human_bytes, reported},
};
use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
};

#[derive(Default, Clone, Copy)]
struct Estimate {
    bytes: u64,
    caches: usize,
    finished: usize,
    incomplete: usize,
}

impl Estimate {
    fn include(&mut self, found: &[cleanup::Finding], prefs: &Prefs, seen: &mut BTreeSet<String>) {
        for cache in found.iter().flat_map(|entry| &entry.caches) {
            if cache.preview.personal_data() || prefs.excludes_path(&cache.path) {
                continue;
            }
            if let Some(path) = cache.path.to_str()
                && seen.insert(path.to_lowercase())
            {
                self.bytes = self.bytes.saturating_add(cache.bytes);
                self.caches += 1;
            }
        }
    }
}

pub(super) struct Measurement {
    readings: Receiver<Estimate>,
    total: usize,
    current: Estimate,
    stop: Arc<AtomicBool>,
    failed: bool,
}

impl Drop for Measurement {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Measurement {
    fn start(ctx: &Context, apps: &[Program], prefs: &Prefs) -> Result<Self, String> {
        let targets: Vec<_> = apps.iter().map(Pending::from_app).collect();
        let total = targets.len();
        let prefs = prefs.clone();
        let (tx, readings) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = stop.clone();
        let redraw = ctx.clone();
        std::thread::Builder::new()
            .spawn(move || {
                let mut seen = BTreeSet::new();
                let mut estimate = Estimate::default();
                for target in targets {
                    if cancelled.load(Ordering::Relaxed) {
                        break;
                    }
                    let app = target.target();
                    if prefs.protected(&app) || cfg!(any(test, feature = "preview")) {
                        // A preview build never measures real folders.
                        estimate.incomplete += 1;
                    } else {
                        match cleanup::scan_with_warnings(&app) {
                            Ok((found, warnings)) => {
                                estimate.include(&found, &prefs, &mut seen);
                                estimate.incomplete += usize::from(!warnings.is_empty());
                            }
                            Err(_) => estimate.incomplete += 1,
                        }
                    }
                    estimate.finished += 1;
                    if tx.send(estimate).is_err() {
                        break;
                    }
                    redraw.request_repaint();
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            readings,
            total,
            current: Estimate::default(),
            stop,
            failed: false,
        })
    }

    fn busy(&self) -> bool {
        !self.failed && self.current.finished < self.total
    }

    fn update(&mut self) {
        while self.busy() {
            match self.readings.try_recv() {
                Ok(next) => self.current = next,
                Err(TryRecvError::Disconnected) => self.failed = true,
                Err(TryRecvError::Empty) => break,
            }
        }
    }
}

impl Flow {
    pub(crate) fn end_queue_review(&mut self) {
        self.estimate = None;
        if !self.running {
            self.quiet = false;
        }
    }
    pub(super) fn measuring(&self) -> bool {
        self.estimate.as_ref().is_some_and(Measurement::busy)
    }

    pub(super) fn estimate_bar(&mut self, ui: &mut Ui, prefs: &Prefs) {
        let known = self.selected.iter().filter(|p| p.size_kb != 0).count();
        let kb = self
            .selected
            .iter()
            .fold(0u64, |sum, p| sum.saturating_add(p.size_kb));
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} · {}  ({known}/{})",
                tr("Reported size"),
                reported(kb),
                self.selected.len()
            ));
            if let Some(measurement) = &mut self.estimate {
                measurement.update();
                let data = measurement.current;
                if measurement.failed {
                    ui.colored_label(danger(), tr("Measurement interrupted"));
                } else if measurement.busy() {
                    ui.spinner();
                    ui.label(format!("{} / {}", data.finished, measurement.total));
                } else {
                    ui.strong(format!(
                        "{} · {} ({})",
                        tr("Cache estimate"),
                        human_bytes(data.bytes),
                        data.caches
                    ));
                    if data.incomplete != 0 {
                        ui.colored_label(
                            danger(),
                            format!("{} · {}", tr("Incomplete"), data.incomplete),
                        );
                    }
                }
            }
            if self.measuring() {
                if ui.small_button(tr("Stop estimate")).clicked() {
                    self.estimate = None;
                }
            } else if ui
                .add_enabled(
                    !cfg!(feature = "preview")
                        && !self.selected.is_empty()
                        && self.selected.len() <= 500,
                    egui::Button::new(tr("Estimate caches")).small(),
                )
                .clicked()
            {
                match Measurement::start(ui.ctx(), &self.selected, prefs) {
                    Ok(worker) => self.estimate = Some(worker),
                    Err(error) => {
                        ui.colored_label(danger(), error);
                    }
                }
            }
        });
        if self.estimate.is_some() {
            note(
                ui,
                "Current AppData caches without personal file hints. Uninstallers can change them. Quarantine frees no space.",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn estimate_ignores_duplicate_personal_and_protected_caches() {
        let mut root = cleanup::sample_finding();
        let mut cache = root.clone();
        cache.path.push("Cache");
        cache.bytes = 31;
        cache.preview = Default::default();
        let mut blocked = cache.clone();
        blocked.path.set_file_name("GPUCache");
        let mut personal = root.clone();
        personal.path.push("Code Cache");
        let mut prefs = Prefs::default();
        prefs.protect_path(blocked.path.to_str().unwrap()).unwrap();
        root.caches = vec![cache, blocked, personal];
        let mut e = Estimate::default();
        e.include(&[root.clone(), root], &prefs, &mut BTreeSet::new());
        assert_eq!((e.bytes, e.caches), (31, 1));
    }
}
