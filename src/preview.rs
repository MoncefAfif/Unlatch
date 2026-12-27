//! Reproducible README screenshot. This feature replaces live inventory,
// blocks every real task and exits after capturing a rendered eframe frame.
use crate::inventory::Program;
use eframe::egui::{Context, Event, ViewportCommand};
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

pub fn capture(ctx: &Context, count: &mut u32, page: &mut crate::Page) {
    *count += 1;
    if *count == 12 {
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
    }
    ctx.request_repaint();
    let captured = ctx.input(|input| {
        for event in &input.events {
            if let Event::Screenshot { image, .. } = event {
                let mut png = png::Encoder::new(
                    File::create(match *page {
                        crate::Page::Installed => "assets/preview.png",
                        crate::Page::Leftovers => "assets/leftovers.png",
                        crate::Page::Recovery => "assets/recovery.png",
                    })
                    .unwrap(),
                    image.width() as u32,
                    image.height() as u32,
                );
                png.set_color(png::ColorType::Rgba);
                png.set_depth(png::BitDepth::Eight);
                let pixels: Vec<_> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                png.write_header()
                    .unwrap()
                    .write_image_data(&pixels)
                    .unwrap();
                return true;
            }
        }
        false
    });
    if captured {
        if *page == crate::Page::Installed {
            *page = crate::Page::Leftovers;
            *count = 0;
        } else if *page == crate::Page::Leftovers {
            *page = crate::Page::Recovery;
            *count = 0;
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}
