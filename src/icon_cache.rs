//! Only visible tiles ask for artwork. Share one texture per DisplayIcon
//! value, including a cached miss when Windows could not read the resource.
use crate::icons;
use egui::{ColorImage, Context, TextureHandle, TextureId};
use std::{
    collections::HashMap,
    sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    thread,
};

const CAPACITY: usize = 64;
const BATCH: usize = 16;
type Images = Vec<(String, Option<ColorImage>)>;

struct Worker {
    requests: SyncSender<Vec<String>>,
    results: Receiver<Images>,
}

impl Worker {
    fn start(ctx: Context) -> Self {
        let (requests, incoming) = sync_channel::<Vec<String>>(1);
        let (ready, results) = sync_channel(1);
        thread::spawn(move || {
            while let Ok(paths) = incoming.recv() {
                let images = paths
                    .into_iter()
                    .map(|path| {
                        let image = icons::load(&path);
                        (path, image)
                    })
                    .collect();
                if ready.send(images).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { requests, results }
    }
}

#[derive(Default)]
pub(crate) struct IconCache {
    entries: HashMap<String, (u64, Option<TextureHandle>)>,
    frame: u64,
    wanted: Vec<String>,
    worker: Option<Worker>,
    busy: bool,
    stale: bool,
}

impl IconCache {
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.wanted.clear();
        // Keep the same worker across refreshes. Its outstanding batch may
        // refer to removed or replaced applications, even at identical paths.
        self.stale = self.busy;
    }

    pub(crate) fn get(&mut self, path: &str) -> Option<TextureId> {
        if path.is_empty() {
            return None;
        }
        if let Some((seen, texture)) = self.entries.get_mut(path) {
            *seen = self.frame;
            return texture.as_ref().map(TextureHandle::id);
        }
        if !self.busy && self.wanted.len() < BATCH && !self.wanted.iter().any(|p| p == path) {
            self.wanted.push(path.to_owned());
        }
        None
    }

    pub(crate) fn receive(&mut self, ctx: &Context) {
        self.frame += 1;
        if !self.busy {
            return;
        }
        let Some(worker) = &self.worker else { return };
        let result = worker.results.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return;
        }
        self.busy = false;
        let Ok(images) = result else {
            self.worker = None;
            return;
        };
        if !self.stale {
            for (path, image) in images {
                let texture =
                    image.map(|img| ctx.load_texture("app-icon", img, Default::default()));
                self.entries.insert(path, (self.frame, texture));
            }
        }
    }

    fn reserve_slots(&mut self) {
        while self.entries.len() + self.wanted.len() > CAPACITY {
            // Never evict a texture in the current draw list. Very tall
            // windows keep initials beyond the cap rather than thrashing.
            let oldest = self
                .entries
                .iter()
                .filter(|(_, (seen, _))| *seen != self.frame)
                .min_by_key(|(_, (seen, _))| *seen)
                .map(|(path, _)| path.clone());
            if let Some(path) = oldest {
                self.entries.remove(&path);
            } else {
                self.wanted.truncate(CAPACITY - self.entries.len());
                break;
            }
        }
    }

    pub(crate) fn dispatch(&mut self, ctx: &Context) {
        self.reserve_slots();
        if self.wanted.is_empty() {
            return;
        }
        // One batch in flight. Scrolling during extraction does not fill a
        // queue with old rows. The next paint requests the latest viewport.
        let worker = self
            .worker
            .get_or_insert_with(|| Worker::start(ctx.clone()));
        self.stale = false;
        self.busy = worker
            .requests
            .try_send(std::mem::take(&mut self.wanted))
            .is_ok();
        if !self.busy {
            self.worker = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_cache_stays_empty_and_visible_requests_are_bounded() {
        let mut cache = IconCache::default();
        let ctx = Context::default();
        assert_eq!(cache.get(""), None);
        cache.dispatch(&ctx);
        assert!(cache.worker.is_none());
        for _ in 0..3 {
            assert_eq!(cache.get("shared"), None);
        }
        assert_eq!(cache.wanted, ["shared"]);
        for i in 0..200 {
            cache.get(&i.to_string());
        }
        assert_eq!(cache.wanted.len(), BATCH);
    }

    #[test]
    fn recent_icons_and_cached_misses_survive_eviction() {
        let mut cache = IconCache::default();
        for i in 0..CAPACITY {
            cache.entries.insert(i.to_string(), (0, None));
        }
        cache.receive(&Context::default());
        assert_eq!(cache.get("0"), None);
        assert!(cache.wanted.is_empty());
        cache.get("new");
        cache.reserve_slots();
        assert!(cache.entries.contains_key("0"));
        assert_eq!(cache.entries.len(), CAPACITY - 1);
    }

    #[test]
    fn refresh_discards_in_flight_batch_without_queuing_obsolete_rows() {
        let ctx = Context::default();
        let (requests, incoming) = sync_channel(1);
        let (ready, results) = sync_channel(1);
        let mut cache = IconCache {
            worker: Some(Worker { requests, results }),
            ..Default::default()
        };
        cache.get("old");
        cache.dispatch(&ctx);
        assert_eq!(incoming.try_recv().unwrap(), ["old"]);
        cache.get("offscreen");
        assert!(cache.wanted.is_empty());
        cache.clear();
        ready.send(vec![("old".into(), None)]).unwrap();
        cache.receive(&ctx);
        assert!(cache.entries.is_empty());
        cache.get("old");
        cache.dispatch(&ctx);
        assert_eq!(incoming.try_recv().unwrap(), ["old"]);
    }
}
