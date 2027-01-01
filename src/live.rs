//! On-demand, bounded installation timeline. The directory handle is read-only.
//! Events can come from any process. They never authorize removal.
use crate::{
    cleanup, inventory,
    monitor::{Format, Preview},
    style::*,
    windows_tools::paths,
};
mod export;
mod recordings;
use egui::{ScrollArea, Ui};
use recordings::{Library, Origin};
use std::{
    collections::{BTreeMap, VecDeque},
    fs::OpenOptions,
    io,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::*,
    System::{IO::*, Threading::WaitForSingleObject},
    UI::Shell::CSIDL_LOCAL_APPDATA,
};
use winreg::{RegKey, enums::*};
type Rows = Arc<Mutex<VecDeque<(u64, String)>>>;

// Keep source health outside the rolling log. A filter or 2,048 later events
// must not hide the fact that one of the watchers failed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Source {
    #[default]
    Starting,
    Ready,
    Polling,
    Incomplete,
    Unavailable,
}

impl Source {
    fn label(self) -> &'static str {
        match self {
            Self::Starting => "Starting",
            Self::Ready => "Ready",
            Self::Polling => "Polling only",
            Self::Incomplete => "Incomplete",
            Self::Unavailable => "Unavailable",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Coverage {
    folder: Source,
    registry: Source,
    apps: Source,
    subscriptions: usize,
    gaps: u64,
    dropped: u64,
}

impl Coverage {
    fn healthy(self) -> bool {
        self.gaps == 0
            && self.dropped == 0
            && self.folder == Source::Ready
            && self.registry == Source::Ready
            && self.apps == Source::Ready
            && self.subscriptions > 0
    }

    fn sample(&mut self, registry: bool, apps: bool, subscriptions: usize, partial: bool) {
        if !registry || !apps {
            self.gaps += 1;
        }
        self.subscriptions = subscriptions;
        self.registry = if !registry {
            Source::Unavailable
        } else if subscriptions == 0 {
            Source::Polling
        } else if partial {
            Source::Incomplete
        } else {
            Source::Ready
        };
        self.apps = if apps {
            Source::Ready
        } else {
            Source::Unavailable
        };
    }

    fn show(self, ui: &mut Ui, running: bool) {
        ui.horizontal_wrapped(|ui| {
            if !running {
                note(ui, "Recording stopped");
            }
            let color = if self.gaps > 0 || self.dropped > 0 {
                danger()
            } else {
                muted()
            };
            ui.colored_label(
                color,
                format!(
                    "{} · {}     {} · {}",
                    tr("Missed or partial readings"),
                    self.gaps,
                    tr("Older events dropped"),
                    self.dropped
                ),
            );
        });
        ui.horizontal_wrapped(|ui| {
            for (label, status) in [
                ("Folder", self.folder),
                ("Registry", self.registry),
                ("Installed apps", self.apps),
            ] {
                let color = match status {
                    Source::Ready => green(),
                    Source::Starting => muted(),
                    _ => danger(),
                };
                let mut text = format!("{} · {}", tr(label), tr(status.label()));
                if label == "Registry" && status != Source::Starting {
                    text.push_str(&format!(" ({}/3)", self.subscriptions));
                }
                ui.colored_label(color, text);
            }
        });
        if self.folder == Source::Unavailable && running {
            ui.colored_label(
                danger(),
                tr("Stop recording, check the folder and try again."),
            );
        } else if self.folder == Source::Incomplete {
            ui.colored_label(
                danger(),
                tr("File events incomplete. Take a fresh snapshot."),
            );
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Scope {
    #[default]
    All,
    Changes,
    Status,
    AfterGap,
}

// Classify only known prefixes. A filename or diagnostic containing an
// action word is never used as a label in a redacted report.
fn event_kind(line: &str) -> (&'static str, bool) {
    let after_gap = line.starts_with("After gap · ");
    let text = line.strip_prefix("After gap · ").unwrap_or(line);
    let kind = [
        "Created",
        "Removed",
        "Modified",
        "Renamed from",
        "Renamed to",
        "Changed",
        "Added",
        "Registry activity",
    ]
    .into_iter()
    .find(|kind| {
        text.strip_prefix(kind)
            .is_some_and(|suffix| suffix.starts_with("   "))
    })
    .unwrap_or("Status");
    (kind, after_gap)
}

struct Filter {
    scope: Scope,
    words: Vec<String>,
}
impl Filter {
    fn new(scope: Scope, text: &str) -> Self {
        let mut words = vec![];
        let text = text.to_lowercase().replace('/', "\\");
        for (i, part) in text.split('"').enumerate() {
            if i % 2 == 0 {
                words.extend(part.split_whitespace().map(str::to_owned));
            } else if !part.trim().is_empty() {
                words.push(part.to_owned());
            }
        }
        Self { scope, words }
    }
    fn active(&self) -> bool {
        self.scope != Scope::All || !self.words.is_empty()
    }
    fn includes(&self, line: &str) -> bool {
        if !self.active() {
            return true;
        }
        let (kind, gap) = event_kind(line);
        let in_scope = match self.scope {
            Scope::All => true,
            Scope::Changes => kind != "Status",
            Scope::Status => kind == "Status",
            Scope::AfterGap => gap,
        };
        if !in_scope || self.words.is_empty() {
            return in_scope;
        }
        let lower = line.to_lowercase().replace('/', "\\");
        self.words.iter().all(|term| {
            lower.contains(term)
                || crate::i18n::matches_label(kind, term)
                || gap && crate::i18n::matches_label("After gap", term)
        })
    }
}

#[derive(Default)]
pub(crate) struct Session {
    path: String,
    branch: String,
    filter: String,
    scope: Scope,
    rows: Rows,
    coverage: Arc<Mutex<Coverage>>,
    stop: Option<Arc<AtomicBool>>,
    started: Option<Instant>,
    initialized: bool,
    origin: Option<Origin>,
    library: Library,
}
impl Drop for Session {
    fn drop(&mut self) {
        self.end()
    }
}
#[derive(Clone)]
struct Log {
    rows: Rows,
    coverage: Arc<Mutex<Coverage>>,
    stop: Arc<AtomicBool>,
    start: Instant,
}
impl Log {
    fn update(&self, change: impl FnOnce(&mut Coverage)) {
        if let Ok(mut state) = self.coverage.lock()
            && !self.stopped()
        {
            change(&mut state);
        }
    }

    fn push(&self, text: String) {
        if let Ok(mut rows) = self.rows.lock()
            && !self.stopped()
        {
            if rows.len() >= 2048 {
                rows.pop_front();
                if let Ok(mut state) = self.coverage.lock() {
                    state.dropped += 1;
                }
            }
            rows.push_back((
                self.start.elapsed().as_secs(),
                text.chars()
                    .filter(|c| !c.is_control())
                    .take(1024)
                    .collect(),
            ));
        }
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
}
fn changes(mut bytes: &[u8], mut write: impl FnMut(String)) -> Option<()> {
    loop {
        let field = |offset| {
            Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?) as usize)
        };
        let next = field(0)?;
        let action = match field(4)? {
            1 => "Created",
            2 => "Removed",
            3 => "Modified",
            4 => "Renamed from",
            5 => "Renamed to",
            _ => return None,
        };
        let len = field(8)?;
        if len == 0 || len % 2 != 0 {
            return None;
        }
        let name: Vec<_> = bytes
            .get(12..12 + len)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        write(format!("{action}   {}", String::from_utf16_lossy(&name)));
        if next == 0 {
            return Some(());
        }
        if next < 12 + len || next % 4 != 0 {
            return None;
        }
        bytes = bytes.get(next..)?;
    }
}
fn files(path: &Path, log: &Log) -> io::Result<()> {
    paths::check_drive(path)?;
    let _guards = cleanup::guard_path(path)?;
    let dir = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
        )
        .open(path)?;
    drop(_guards);
    let h = dir.as_raw_handle();
    let mut buffer = vec![0u32; 16384];
    let mask = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_LAST_WRITE
        | FILE_NOTIFY_CHANGE_SIZE;
    let mut first = true;
    while !log.stopped() {
        let mut n = 0;
        // SAFETY: one request per handle. Both the aligned allocation and
        // OVERLAPPED stay live until GetOverlappedResult confirms completion,
        // even on cancellation, timeout or a failed wait.
        unsafe {
            let mut op: OVERLAPPED = std::mem::zeroed();
            if ReadDirectoryChangesW(
                h,
                buffer.as_mut_ptr().cast(),
                65536,
                1,
                mask,
                std::ptr::null_mut(),
                &mut op,
                None,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut wait = WAIT_TIMEOUT;
            while !log.stopped() && wait == WAIT_TIMEOUT {
                if first {
                    log.update(|s| s.folder = Source::Ready);
                    log.push("Watching folder and descendants".into());
                    first = false;
                }
                wait = WaitForSingleObject(h, 200);
            }
            if wait != WAIT_OBJECT_0 {
                CancelIoEx(h, &op);
            }
            let ok = GetOverlappedResult(h, &op, &mut n, 1);
            if log.stopped() {
                return Ok(());
            }
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            if n > 65536 {
                return Err(io::Error::other("Invalid directory response"));
            }
            let data = std::slice::from_raw_parts(buffer.as_ptr().cast(), n as usize);
            if changes(data, |s| log.push(s)).is_none() {
                log.update(|s| {
                    s.folder = Source::Incomplete;
                    s.gaps += 1;
                });
                log.push("File events incomplete. Take a fresh snapshot.".into());
            }
        }
    }
    Ok(())
}
fn watch_folder(path: &Path, log: &Log) {
    if let Err(e) = files(path, log) {
        log.update(|s| {
            s.folder = Source::Unavailable;
            s.gaps += 1;
        });
        log.push(format!("Folder watch stopped. {e}"));
    }
}
// None means the key was enumerated but its timestamp could not be read.
// Presence is still known, so don't invent a removal or suppress other keys.
type State = BTreeMap<String, Option<String>>;
fn diff_keys(before: &State, after: &State, mut send: impl FnMut(&str, String)) {
    for (id, name) in after {
        match (before.get(id), name) {
            (None, name) => send(id, format!("Added   {}", name.as_ref().unwrap_or(id))),
            (Some(Some(old)), Some(new)) if old != new => {
                send(id, format!("Changed   {old} → {new}"))
            }
            _ => {}
        }
    }
    for (id, name) in before {
        if !after.contains_key(id) {
            send(id, format!("Removed   {}", name.as_ref().unwrap_or(id)));
        }
    }
}
#[cfg(test)]
fn diff(before: &State, after: &State, mut send: impl FnMut(String)) {
    diff_keys(before, after, |_, event| send(event));
}
fn retain_stamps(current: &mut State, previous: Option<&State>) -> bool {
    let mut incomplete = false;
    for (id, reading) in current {
        if reading.is_none() {
            incomplete = true;
            // Compare the next readable timestamp with the last known one.
            *reading = previous.and_then(|p| p.get(id)).cloned().flatten();
        }
    }
    incomplete
}
fn programs() -> Option<State> {
    let (apps, warnings) = inventory::list_with_warnings().ok()?;
    if !warnings.is_empty() || apps.len() > 8192 {
        return None;
    }
    Some(
        apps.into_iter()
            .map(|p| (p.id, Some(format!("{}  {}", p.name, p.version))))
            .collect(),
    )
}
fn branch_valid(s: &str) -> bool {
    s.len() < 512
        && s.split('\\')
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("software"))
        && s.split('\\').all(|c| {
            !c.is_empty()
                && c != "."
                && c != ".."
                && !c.contains(['/', ':'])
                && !c.chars().any(char::is_control)
        })
}
// Subscribe before the baseline so a burst of transient writes is visible
// even when the next inventory sample has already returned to its old state.
struct Subscription {
    key: RegKey,
    event: std::os::windows::io::OwnedHandle,
    name: String,
}
impl Subscription {
    fn subscribe(key: RegKey, name: String) -> io::Result<Self> {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        // SAFETY: no pointers are retained by CreateEventW. The RAII wrapper
        // closes the key before dropping the event on the registering thread.
        let handle = unsafe {
            windows_sys::Win32::System::Threading::CreateEventW(
                std::ptr::null(),
                0,
                0,
                std::ptr::null(),
            )
        };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        let event = unsafe { OwnedHandle::from_raw_handle(handle) };
        let s = Self { key, event, name };
        s.arm()?;
        Ok(s)
    }
    fn arm(&self) -> io::Result<()> {
        use windows_sys::Win32::System::Registry::{
            REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME, RegNotifyChangeKeyValue,
        };
        // SAFETY: the key and event remain owned by this subscription.
        let result = unsafe {
            RegNotifyChangeKeyValue(
                self.key.raw_handle(),
                1,
                REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                self.event.as_raw_handle(),
                1,
            )
        };
        if result != 0 {
            Err(io::Error::from_raw_os_error(result as i32))
        } else {
            Ok(())
        }
    }
    fn poll(&self, log: &Log) -> bool {
        // SAFETY: self retains ownership of the event.
        match unsafe { WaitForSingleObject(self.event.as_raw_handle(), 0) } {
            WAIT_TIMEOUT => true,
            WAIT_OBJECT_0 => {
                let armed = self.arm().is_ok();
                log.push(format!("Registry activity   {}", self.name));
                armed
            }
            _ => false,
        }
    }
}
fn roots() -> [(
    windows_sys::Win32::System::Registry::HKEY,
    &'static str,
    u32,
); 3] {
    [
        (HKEY_CURRENT_USER, "HKCU", KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, "HKLM", KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, "HKLM (32)", KEY_WOW64_32KEY),
    ]
}
fn registry(branch: &str) -> Option<State> {
    let mut state = State::new();
    for (root, label, view) in roots() {
        let key = match RegKey::predef(root).open_subkey_with_flags(branch, KEY_READ | view) {
            Ok(k) => k,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return None,
        };
        let name = format!(r"{label}\{branch}");
        state.insert(name.clone(), Some(name.clone()));
        for entry in key.enum_keys() {
            if state.len() > 4096 {
                return None;
            }
            let sub = entry.ok()?;
            let name = format!(r"{name}\{sub}");
            let stamp = key
                .open_subkey_with_flags(&sub, KEY_QUERY_VALUE | view)
                .and_then(|k| k.query_info())
                .ok()
                .map(|m| m.last_write_time);
            let desc = stamp
                .map(|t| format!("{}   [{:x}{:08x}]", name, t.dwHighDateTime, t.dwLowDateTime));
            state.insert(name, desc);
        }
    }
    Some(state)
}
// Treat a failed enumeration as a gap, never as an empty or replacement
// baseline. A change first seen after recovery has an uncertain time.
#[derive(Default)]
struct Reading {
    last: Option<State>,
    missed: bool,
    unreadable: std::collections::BTreeSet<String>,
}
impl Reading {
    fn observe(&mut self, current: Option<State>, mut send: impl FnMut(String)) {
        let Some(mut next) = current else {
            self.missed = true;
            return;
        };
        // A key with a missing timestamp is still present. Keep its last
        // known value, but mark only that key's next difference as uncertain.
        // Reading a neighbouring key successfully must not close this gap.
        let mut unreadable = std::collections::BTreeSet::new();
        for (id, value) in &next {
            if value.is_none() {
                unreadable.insert(id.clone());
            }
        }
        if !unreadable.is_empty() {
            retain_stamps(&mut next, self.last.as_ref());
        }
        if let Some(old) = &self.last {
            diff_keys(old, &next, |id, event| {
                send(if self.missed || self.unreadable.contains(id) {
                    format!("After gap · {event}")
                } else {
                    event
                });
            });
        }
        self.last = Some(next);
        self.unreadable = unreadable;
        self.missed = false;
    }
}
fn watch_registry(branch: String, log: Log) {
    let mut watches = Vec::new();
    let mut partial = false;
    for (root, label, view) in roots() {
        let key = match RegKey::predef(root).open_subkey_with_flags(&branch, KEY_NOTIFY | view) {
            Ok(key) => key,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => {
                partial = true;
                continue;
            }
        };
        match Subscription::subscribe(key, format!(r"{label}\{branch}")) {
            Ok(watch) => watches.push(watch),
            Err(_) => partial = true,
        }
    }
    log.push(format!("Live registry subscriptions   {} / 3 existing branches. Other changes use periodic comparisons.",watches.len()));
    let mut prev = Reading::default();
    let mut apps = Reading::default();
    let mut warned = false;
    while !log.stopped() {
        let start = Instant::now();
        let current = registry(&branch);
        let gap = current
            .as_ref()
            .is_some_and(|state| state.values().any(Option::is_none));
        let next = programs();
        let valid = (current.is_some(), next.is_some());
        if (gap || !valid.0 || !valid.1) && !warned {
            log.push(
                "Some registry or app data is unavailable. Incomplete comparisons skipped.".into(),
            );
            warned = true;
        }
        log.update(|s| {
            s.sample(valid.0, valid.1, watches.len(), partial || gap);
            if gap && valid.1 {
                s.gaps += 1;
            }
        });
        if prev.last.is_none() && current.is_some() {
            log.push("Registry timeline ready".into());
        }
        prev.observe(current, |line| log.push(line));
        apps.observe(next, |line| log.push(line));
        loop {
            let previous = watches.len();
            watches.retain(|s| s.poll(&log));
            if watches.len() != previous {
                partial = true;
                log.update(|s| {
                    s.subscriptions = watches.len();
                    s.gaps += 1;
                    if valid.0 {
                        s.registry = if watches.is_empty() {
                            Source::Polling
                        } else {
                            Source::Incomplete
                        };
                    }
                });
                log.push(format!(
                    "Registry notifications reduced to {} / 3 branches.",
                    watches.len()
                ));
            }
            if log.stopped() || start.elapsed() >= Duration::from_secs(1) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
impl Session {
    #[cfg(test)]
    pub(crate) fn sample_timeline(&mut self) {
        self.started = Some(Instant::now());
        *self.rows.lock().unwrap() = VecDeque::from([
            (0, "Registry timeline ready".to_owned()),
            (2, "Added   Private Editor".to_owned()),
            (3, "After gap · Removed   Other Tool".to_owned()),
        ]);
        self.coverage.lock().unwrap().gaps = 1;
    }

    fn end(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.store(true, Ordering::Release);
            if let Some(origin) = &mut self.origin {
                origin.finish();
            }
        }
    }
    fn start(&mut self) {
        self.end();
        self.origin = Some(Origin::start(&self.path, &self.branch));
        self.library.reset_binding();
        self.filter.clear();
        self.scope = Scope::All;
        let stop = Arc::new(AtomicBool::new(false));
        self.rows = Rows::default();
        self.coverage = Default::default();
        let start = Instant::now();
        self.started = Some(start);
        self.stop = Some(stop.clone());
        let log = Log {
            rows: self.rows.clone(),
            coverage: self.coverage.clone(),
            stop,
            start,
        };
        let dir = PathBuf::from(&self.path);
        let l = log.clone();
        std::thread::spawn(move || watch_folder(&dir, &l));
        let b = self.branch.clone();
        std::thread::spawn(move || watch_registry(b, log));
    }
    pub fn running(&self) -> bool {
        self.stop.is_some()
    }
    fn coverage(&self) -> Coverage {
        self.coverage.lock().map(|s| *s).unwrap_or_default()
    }
    pub(crate) fn healthy(&self) -> bool {
        self.running() && self.coverage().healthy()
    }
    pub fn show(
        &mut self,
        ui: &mut Ui,
        focus: bool,
        apps: &[crate::Program],
    ) -> Option<Result<Preview, String>> {
        let mut preview = None;
        self.library.poll(ui);
        if !self.initialized {
            self.initialized = true;
            self.branch = r"Software\Microsoft\Windows\CurrentVersion\Uninstall".into();
            if !cfg!(any(test, feature = "preview"))
                && let Ok(p) = cleanup::known_folder(CSIDL_LOCAL_APPDATA)
            {
                self.path = p.to_string_lossy().into_owned();
            }
        }
        card().show(ui,|ui|{
            ui.set_width(ui.available_width()-2.);
            ui.horizontal_wrapped(|ui|{
                heading(ui,"Installation timeline",18.);
                if self.running(){
                    ui.ctx().request_repaint_after(Duration::from_millis(350));
                    let color = if self.healthy() { green() } else { muted() };
                    ui.colored_label(color,format!("●  {} s",self.started.map_or(0,|t|t.elapsed().as_secs())));
                    if button(ui,"Stop recording",true).clicked(){self.end();}
                }else{
                    ui.add_enabled_ui(!cfg!(feature="preview") && !self.library.busy() && !self.path.is_empty() && branch_valid(&self.branch),|ui|{
                        if button(ui,"Start recording",true).clicked(){self.start();}
                    });
                    if self.started.is_some() && !self.library.busy() && button(ui,"Clear timeline",false).clicked(){self.clear_timeline();}
                }
            });
            if self.started.is_some() {
                self.coverage().show(ui,self.running());
            }
            note(ui,"Live file events in one folder. Every second, compare apps and immediate subkeys under HKCU and HKLM. Other programs can contribute changes.");
            if self.origin.is_some() && !self.running(){note(ui,"Next recording");}
            ui.add_enabled_ui(!self.running(),|ui|{
                egui::Grid::new("live path").num_columns(2).show(ui,|ui|{
                    ui.label(tr("Local folder"));ui.add(egui::TextEdit::singleline(&mut self.path).desired_width((ui.available_width()-24.).max(175.)));ui.end_row();
                    ui.label(tr("Registry branch"));ui.add(egui::TextEdit::singleline(&mut self.branch).desired_width((ui.available_width()-24.).max(175.)));ui.end_row();
                });
            });
            if !branch_valid(&self.branch){ui.colored_label(danger(),r"Enter a branch under Software\…");}
            note(ui,"Only the latest 2,048 events are kept in memory. Starting a session clears the previous timeline.");
            if !self.running(){
                self.recording_controls(ui,apps);
            }
            if self.started.is_some(){
                if let Some(origin)=&self.origin {
                    origin.show(ui);
                    if !self.library.binding.name.is_empty(){ui.label(self.library.binding.title());}
                }
                preview = self.events(ui, focus);
            }
        });
        preview
    }
    fn events(&mut self, ui: &mut Ui, focus: bool) -> Option<Result<Preview, String>> {
        let bar = row_rect(ui, 38.);
        let field = search_input(ui, bar, &mut self.filter, "Filter events", focus);
        if focus {
            field.scroll_to_me(Some(egui::Align::Center));
        }
        let mut changed = field.changed();
        ui.horizontal_wrapped(|ui| {
            for (scope, label) in [
                (Scope::All, "All events"),
                (Scope::Changes, "Changes only"),
                (Scope::Status, "Status"),
                (Scope::AfterGap, "After gap"),
            ] {
                changed |= ui
                    .selectable_value(&mut self.scope, scope, tr(label))
                    .changed();
            }
        });
        let filter = Filter::new(self.scope, &self.filter);
        // Release the capture lock before rendering controls or building
        // a preview. A preview takes its own lock on a stopped log.
        let (lines, total) = {
            let Ok(rows) = self.rows.lock() else {
                ui.colored_label(danger(), tr("Timeline unavailable."));
                return None;
            };
            let lines = rows
                .iter()
                .rev()
                .filter(|(_, line)| filter.includes(line))
                .cloned()
                .collect::<Vec<_>>();
            (lines, rows.len())
        };
        let mut preview = None;
        ui.horizontal_wrapped(|ui| {
            note(
                ui,
                format!("{}  ·  {} / {}", tr("Events"), lines.len(), total),
            );
            if !self.running() {
                for (label, format) in [
                    ("Timeline CSV", Format::Csv),
                    ("Timeline JSON", Format::Json),
                ] {
                    if button(ui, label, false).clicked() {
                        preview = Some(self.preview(format, false));
                    }
                }
                note(
                    ui,
                    if filter.active() {
                        "Exports matching events and full coverage counts."
                    } else {
                        "Exports all retained events."
                    },
                );
            }
        });
        if lines.is_empty() && filter.active() {
            note(ui, "No matching events");
        }
        let linked = self.library.binding.folded_name();
        if !linked.is_empty() {
            note(
                ui,
                "Event names are clues only. Unattributed activity may belong to other programs.",
            );
        }
        let mut scroll = ScrollArea::vertical().max_height(210.).id_salt("events");
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(ui, 19., lines.len(), |ui, range| {
            for (t, s) in &lines[range] {
                let line = if linked.is_empty() {
                    format!("+{t:04}s    {s}")
                } else {
                    format!("+{t:04}s    {}  ·  {s}", tr(recordings::hint(s, &linked)))
                };
                ui.add(egui::Label::new(&line).truncate())
                    .on_hover_text(line);
            }
        });
        preview
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receives_real_disposable_folder_event_and_cancels() {
        let dir = std::env::temp_dir().join(format!(
            "unlatch-watch-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let log = Log {
            start: Instant::now(),
            stop: Arc::new(AtomicBool::new(false)),
            rows: Rows::default(),
            coverage: Default::default(),
        };
        let watcher = log.clone();
        let p = dir.clone();
        let handle = std::thread::spawn(move || files(&p, &watcher));
        let wait = |s: &str| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(4) {
                if log
                    .rows
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|(_, line)| line.contains(s))
                {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10))
            }
            false
        };
        let ready = wait("Watching");
        assert_eq!(log.coverage.lock().unwrap().folder, Source::Ready);
        let file = dir.join("unlatch-event.txt");
        std::fs::write(&file, b"fixture").unwrap();
        let seen = wait("unlatch-event.txt");
        log.stop.store(true, Ordering::Release);
        handle.join().unwrap().unwrap();
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert!(ready && seen);
    }
    #[test]
    fn missing_folder_stays_visible_when_later_events_roll_the_log() {
        let missing = std::env::temp_dir().join(format!(
            "unlatch-missing-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut session = Session::default();
        assert!(!session.running());
        let stop = Arc::new(AtomicBool::new(false));
        session.stop = Some(stop.clone());
        let log = Log {
            start: Instant::now(),
            stop,
            rows: session.rows.clone(),
            coverage: session.coverage.clone(),
        };
        log.update(|s| s.sample(true, true, 3, false));
        assert!(!session.healthy());
        watch_folder(&missing, &log);
        for _ in 0..2048 {
            log.push("Registry activity".into());
        }
        assert!(!session.healthy());
        assert_eq!(session.coverage().folder, Source::Unavailable);
        assert_eq!(session.coverage().registry, Source::Ready);
        session.end();
        assert!(!session.running());
    }

    #[test]
    fn partial_subscriptions_and_failed_samples_do_not_signal_full_capture() {
        let mut s = Coverage {
            folder: Source::Ready,
            ..Default::default()
        };
        assert!(!s.healthy());
        s.sample(true, true, 2, false);
        assert!(s.healthy());
        s.sample(true, true, 1, true);
        assert_eq!(s.registry, Source::Incomplete);
        assert!(!s.healthy());
        s.sample(true, true, 0, true);
        assert_eq!(s.registry, Source::Polling);
        assert!(!s.healthy());
        s.sample(false, true, 3, false);
        assert_eq!(s.registry, Source::Unavailable);
        assert!(!s.healthy());
        s.sample(true, false, 3, false);
        assert_eq!(s.apps, Source::Unavailable);
        assert!(!s.healthy());
    }
    #[test]
    fn notifications_are_bounded_and_utf16() {
        let mut b = vec![0u8; 12];
        b[4] = 1;
        b[8] = 2;
        b.extend([b'a', 0]);
        let mut lines = vec![];
        changes(&b, |s| lines.push(s)).unwrap();
        assert_eq!(lines, ["Created   a"]);
        for n in 0..b.len() {
            assert!(changes(&b[..n], |_| {}).is_none());
        }
        b[0] = 4;
        assert!(changes(&b, |_| {}).is_none());
    }
    #[test]
    fn registry_notification_on_disposable_branch() {
        let root = RegKey::predef(HKEY_CURRENT_USER);
        let name = format!(
            r"Software\Unlatch-Test-Notify-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let (key, _) = root.create_subkey(&name).unwrap();
        let watch = Subscription::subscribe(key, name.clone()).unwrap();
        let log = Log {
            start: Instant::now(),
            stop: Arc::new(AtomicBool::new(false)),
            rows: Rows::default(),
            coverage: Default::default(),
        };
        watch.key.set_value("UnlatchFixture", &"before").unwrap();
        for _ in 0..100 {
            watch.poll(&log);
            if !log.rows.lock().unwrap().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(watch);
        root.delete_subkey(&name).unwrap();
        assert_eq!(log.rows.lock().unwrap().len(), 1);
    }
    #[test]
    fn timeline_matches_updates_by_registration() {
        let mut a = State::new();
        a.insert("p".into(), Some("old".into()));
        let mut b = a.clone();
        b.insert("p".into(), Some("new".into()));
        let mut events = vec![];
        diff(&a, &b, |s| events.push(s));
        assert_eq!(events, ["Changed   old → new"]);
        assert!(branch_valid(r"Software\Example"));
        assert!(!branch_valid(r"Software\..\System"));
        assert!(!branch_valid("SYSTEM"));
    }
    #[test]
    fn partial_registry_gap_taints_only_the_affected_key_until_the_next_reading() {
        let mut r = Reading::default();
        let state = |a: Option<&str>, b: &str| {
            Some(State::from([
                ("a".into(), a.map(str::to_owned)),
                ("b".into(), Some(b.into())),
            ]))
        };
        let mut events = Vec::new();
        for sample in [
            state(Some("A"), "M"),
            state(None, "N"),
            state(None, "N"),
            state(Some("B"), "O"),
            state(Some("C"), "O"),
        ] {
            r.observe(sample, |line| events.push(line));
        }
        assert_eq!(
            events,
            [
                "Changed   M → N",
                "After gap · Changed   A → B",
                "Changed   N → O",
                "Changed   B → C"
            ]
        );
        let filter = Filter::new(Scope::AfterGap, "");
        assert_eq!(events.iter().filter(|e| filter.includes(e)).count(), 1);
    }
    #[test]
    fn missing_timestamps_do_not_invent_changes_or_mask_other_keys() {
        let known = |stamp: &str| Some(stamp.to_string());
        let a = State::from([("key".into(), known("1010")), ("other".into(), known("1"))]);
        let mut b = State::from([("key".into(), None), ("other".into(), known("2"))]);
        let mut lines = Vec::new();
        diff(&a, &b, |line| lines.push(line));
        assert_eq!(lines, ["Changed   1 → 2"]);
        assert!(retain_stamps(&mut b, Some(&a)));
        lines.clear();
        diff(&a, &b, |line| lines.push(line));
        let mut c = b.clone();
        c.insert("key".into(), known("1010"));
        assert!(!retain_stamps(&mut c, Some(&b)));
        diff(&b, &c, |line| lines.push(line));
        assert_eq!(lines, ["Changed   1 → 2"]);
        c.insert("key".into(), known("2020"));
        diff(&b, &c, |line| lines.push(line));
        assert_eq!(lines.last().unwrap(), "Changed   1010 → 2020");
    }
    #[test]
    fn initially_unreadable_stamps_need_a_first_reading_before_comparison() {
        let mut unknown = State::from([("key".into(), None)]);
        assert!(retain_stamps(&mut unknown, None));
        let known = State::from([("key".into(), Some("stamp".into()))]);
        let mut lines = Vec::new();
        diff(&State::new(), &unknown, |line| lines.push(line));
        diff(&unknown, &known, |line| lines.push(line));
        diff(&unknown, &State::new(), |line| lines.push(line));
        assert_eq!(lines, ["Added   key", "Removed   key"]);
    }
    #[test]
    fn timeline_has_bounded_memory() {
        let log = Log {
            start: Instant::now(),
            stop: Arc::new(AtomicBool::new(false)),
            rows: Rows::default(),
            coverage: Default::default(),
        };
        for i in 0..3000 {
            log.push(i.to_string())
        }
        let rows = log.rows.lock().unwrap();
        assert_eq!(rows.len(), 2048);
        assert_eq!(rows.front().unwrap().1, "952");
        assert_eq!(log.coverage.lock().unwrap().dropped, 952);
    }
    #[test]
    fn readings_survive_gaps_and_coverage_keeps_its_warning() {
        let mut readings = Reading::default();
        let mut status = Coverage {
            folder: Source::Ready,
            ..Default::default()
        };
        let a = State::from([("a".into(), Some("Editor".into()))]);
        let mut b = a.clone();
        b.insert("b".into(), Some("Player".into()));
        let mut lines = vec![];
        for sample in [Some(a), None, None, Some(b.clone()), Some(b)] {
            status.sample(true, sample.is_some(), 3, false);
            readings.observe(sample, |event| lines.push(event));
        }
        assert_eq!(lines, ["After gap · Added   Player"]);
        assert_eq!(status.gaps, 2);
        assert_eq!(status.apps, Source::Ready);
        assert!(!status.healthy());
        let mut fresh = Reading::default();
        fresh.observe(None, |_| panic!("failed reading"));
        fresh.observe(readings.last, |_| panic!("first valid reading"));
    }
}
