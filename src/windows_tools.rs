//! Optional, user-initiated Windows operations. No inventory work on startup.
pub(crate) mod paths;
mod ui;
pub(crate) mod windows;

pub(crate) use paths::missing_uninstaller;
pub(crate) use ui::WindowsTools;
