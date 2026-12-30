use resvg::{tiny_skia, usvg};
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/unlatch.svg");
    println!("cargo:rerun-if-changed=assets/version.rc");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let tree = usvg::Tree::from_data(
        include_bytes!("assets/unlatch.svg"),
        &usvg::Options::default(),
    )
    .unwrap();
    let mut icons = ico::IconDir::new(ico::ResourceType::Icon);
    for size in [16, 24, 32, 48, 64, 128, 256] {
        let mut pixmap = tiny_skia::Pixmap::new(size, size).unwrap();
        let factor = size as f32 / tree.size().width();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(factor, factor),
            &mut pixmap.as_mut(),
        );
        let rgba: Vec<_> = pixmap
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect();
        if size == 128 {
            fs::write(out.join("icon.rgba"), &rgba).unwrap();
        }
        icons.add_entry(
            ico::IconDirEntry::encode(&ico::IconImage::from_rgba_data(size, size, rgba)).unwrap(),
        );
    }
    let icon = out.join("unlatch.ico");
    icons.write(fs::File::create(&icon).unwrap()).unwrap();
    let rc = out.join("unlatch.rc");
    // Keep Explorer, the CLI and the About dialog on the same release.
    let numeric = format!(
        "{},{},{},0",
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH")
    );
    let version_info = include_str!("assets/version.rc")
        .replace("@VERSION_NUMERIC@", &numeric)
        .replace("@VERSION@", env!("CARGO_PKG_VERSION"));
    fs::write(
        &rc,
        format!(
            "1 ICON \"{}\"\n{}",
            icon.display().to_string().replace('\\', "/"),
            version_info
        ),
    )
    .unwrap();
    embed_resource::compile(rc, embed_resource::NONE)
        .manifest_required()
        .unwrap();
}
