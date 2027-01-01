//! Reproducible README screenshot. This feature replaces live inventory,
// blocks every real task and exits after capturing a rendered frame.
use crate::inventory::Program;
use crate::{App, Page};
use std::fs::File;

pub fn samples() -> Vec<Program> {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    [
        (
            "Alpine Studio",
            "Alpine Creative",
            "4.8.2",
            "2026-09-24",
            842,
            167,
        ),
        ("Boreal Notes", "Boreal", "2.15.0", "2026-08-14", 124, -1),
        (
            "Cadence Audio",
            "Soundhouse",
            "9.1.4",
            "2026-11-02",
            561,
            40,
        ),
        (
            "Daylight Calendar",
            "Daylight Labs",
            "5.1",
            "2026-03-10",
            38,
            -1,
        ),
        (
            "Evergreen Browser",
            "Evergreen",
            "129.6.3",
            "2026-11-16",
            437,
            13,
        ),
        ("Fieldwork", "Form Tools", "1.0.9", "2026-10-15", 105, -1),
        (
            "Glasswing Player",
            "Glasswing",
            "3.2.1",
            "2026-08-01",
            210,
            116,
        ),
        (
            "Highland Maps",
            "Wayfinder",
            "6.2.4",
            "2026-04-25",
            1315,
            -1,
        ),
        (
            "Lumen Editor",
            "Lumen Project",
            "24.8",
            "2026-07-11",
            301,
            70,
        ),
        (
            "Northwind Mail",
            "Northwind Software",
            "10.5",
            "2026-11-12",
            227,
            14,
        ),
        ("Sundial", "Daylight Labs", "2.3.2", "2026-06-23", 44, -1),
    ]
    .into_iter()
    .enumerate()
    .map(
        |(i, (name, publisher, version, installed, mb, icon))| Program {
            name: name.into(),
            publisher: publisher.into(),
            version: version.into(),
            installed: installed.into(),
            id: name.into(),
            size_kb: mb * 1024,
            per_user: i % 2 == 0,
            icon: if icon >= 0 {
                format!(r"{root}\System32\shell32.dll,{icon}")
            } else {
                String::new()
            },
            ..Default::default()
        },
    )
    .collect()
}

pub fn history() -> Vec<crate::history::Event> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    [
        (
            120,
            "Alpine Studio",
            "Back up and remove key",
            r"HKCU\Software\Alpine Studio",
            true,
        ),
        (
            125,
            "Alpine Studio",
            "Move to recovery",
            r"C:\Users\Demo\AppData\Local\Alpine Studio · 184 MB",
            true,
        ),
        (
            5400,
            "Cedar Player",
            "Restore folder",
            r"C:\Users\Demo\AppData\Roaming\Cedar Player",
            true,
        ),
        (
            5500,
            "Cedar Player",
            "Restore folder",
            r"C:\Users\Demo\AppData\Roaming\Cedar Player — The original folder already exists.",
            false,
        ),
        (
            86400,
            "Cedar Player",
            "Move to recovery",
            r"C:\Users\Demo\AppData\Roaming\Cedar Player · 3.2 MB",
            true,
        ),
    ]
    .into_iter()
    .map(
        |(delay, app, action, detail, success)| crate::history::Event {
            time: now.saturating_sub(delay),
            app: app.into(),
            action: action.into(),
            detail: detail.into(),
            success,
        },
    )
    .collect()
}

/// Capture the actual software framebuffer, before any desktop composition.
pub fn capture(app: &mut App, size: [usize; 2], pixels: &[u32]) -> bool {
    app.frame_count += 1;
    if app.frame_count < 12 {
        return false;
    }
    let path = match app.page {
        Page::Installed if matches!(app.dialog, Some(crate::Dialog::Details(_))) => {
            "assets/details.png"
        }
        Page::Installed if app.nav.view == crate::navigator::View::Grid => "assets/grid.png",
        Page::Installed => "assets/preview.png",
        Page::Deep => "assets/deep.png",
        Page::Discover => "assets/explore.png",
        Page::Leftovers => "assets/leftovers.png",
        Page::Recovery => "assets/recovery.png",
        Page::History => "assets/history.png",
        Page::Dashboard => "assets/dashboard.png",
        Page::Settings => "assets/settings.png",
        Page::Monitor => "assets/monitor.png",
        Page::Windows => "assets/windows-tools.png",
    };
    let mut png = png::Encoder::new(File::create(path).unwrap(), size[0] as u32, size[1] as u32);
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    let rgb: Vec<_> = pixels
        .iter()
        .flat_map(|&p| {
            let [_, r, g, b] = p.to_be_bytes();
            [r, g, b]
        })
        .collect();
    png.write_header().unwrap().write_image_data(&rgb).unwrap();
    app.frame_count = 0;
    app.page = match app.page {
        Page::Installed if app.dialog.is_some() => {
            app.dialog = None;
            app.nav.view = crate::navigator::View::Grid;
            Page::Installed
        }
        Page::Installed if app.nav.view != crate::navigator::View::Grid => {
            let mut example = app.catalog.apps[0].clone();
            example.location = r"C:\Program Files\Boreal Notes".into();
            example.command = r#""C:\Program Files\Boreal Notes\Uninstall.exe""#.into();
            app.dialog = Some(crate::Dialog::Details(example));
            Page::Installed
        }
        Page::Installed => Page::Leftovers,
        Page::Deep => Page::Discover,
        Page::Discover => return true,
        Page::Leftovers => Page::Recovery,
        Page::Recovery => Page::History,
        Page::History => {
            app.prefs.theme = crate::style::Theme::Dark;
            Page::Dashboard
        }
        Page::Dashboard => Page::Settings,
        Page::Settings => Page::Monitor,
        Page::Monitor => Page::Windows,
        Page::Windows => Page::Deep,
    };
    false
}
