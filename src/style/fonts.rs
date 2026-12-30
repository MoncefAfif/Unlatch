//! The system faces are shared across contexts and DPI changes. Keep the
//! mapping owners alive while egui borrows their bytes.
use memmap2::Mmap;
use std::{
    ffi::OsString,
    fs::{self, File},
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::OnceLock,
};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ},
    System::SystemInformation::GetSystemWindowsDirectoryW,
};

const FACES: [&[&str]; 3] = [
    &["segoeui.ttf", "tahoma.ttf", "arial.ttf"],
    &["seguisb.ttf", "segoeuib.ttf", "tahomabd.ttf", "arialbd.ttf"],
    &["SegoeIcons.ttf", "segmdl2.ttf"],
];

enum Face {
    Mapped(Mmap),
    Owned(Vec<u8>),
}

impl Face {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Mapped(mapping) => mapping,
            Self::Owned(data) => data,
        }
    }
}

fn directory() -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    // SAFETY: buf is writable and the length is in UTF-16 code units.
    let len = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(&buf[..len])).join("Fonts"))
}

fn map_font(path: &Path) -> Option<Mmap> {
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .open(path)
        .ok()?;
    // SAFETY: only the fixed Windows system faces above are mapped. The
    // read handle excludes existing and future writers, and memmap2 retains
    // a duplicate for the mapping's lifetime. Replacing a directory entry
    // leaves the old file object backing this immutable view.
    let map = unsafe { Mmap::map(&file) }.ok()?;
    (!map.is_empty()).then_some(map)
}

fn load(path: &Path) -> Option<Face> {
    // A sharing conflict or a filesystem without mappings should still
    // allow the same face to be used via the ordinary read path.
    map_font(path).map(Face::Mapped).or_else(|| {
        fs::read(path)
            .ok()
            .filter(|data| !data.is_empty())
            .map(Face::Owned)
    })
}

pub(super) fn system_fonts() -> [Option<&'static [u8]>; 3] {
    static FONTS: OnceLock<[Option<Face>; 3]> = OnceLock::new();
    let faces = FONTS.get_or_init(|| {
        let root = directory();
        FACES.map(|names| {
            let root = root.as_ref()?;
            names.iter().find_map(|file| load(&root.join(file)))
        })
    });
    faces.each_ref().map(|face| face.as_ref().map(Face::bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_bytes_are_shared_across_contexts() {
        let first = system_fonts();
        let second = system_fonts();
        for (a, b) in first.into_iter().zip(second) {
            assert_eq!(a.map(<[u8]>::as_ptr), b.map(<[u8]>::as_ptr));
            assert!(a.is_none_or(|face| !face.is_empty()));
        }
    }

    #[test]
    fn installed_faces_match_the_original_bytes() {
        let Some(root) = directory() else { return };
        for (names, face) in FACES.into_iter().zip(system_fonts()) {
            let expected = names
                .iter()
                .find_map(|file| fs::read(root.join(file)).ok().filter(|v| !v.is_empty()));
            assert!(face == expected.as_deref());
        }
    }

    #[test]
    fn missing_font_allows_fallback() {
        assert!(load(Path::new("")).is_none());
    }
}
