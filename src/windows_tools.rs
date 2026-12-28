//! Optional, user-initiated Windows operations. No inventory work on startup.
mod paths;
mod ui;
mod windows;

pub(crate) use paths::missing_uninstaller;
pub(crate) use ui::WindowsTools;
