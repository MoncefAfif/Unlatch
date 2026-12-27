//! Read registered Windows icons on a worker thread. No shell association
//! lookup, executable launch, or fallback to the uninstall command.
use crate::inventory::Program;
use eframe::egui::ColorImage;
use std::{
    fs,
    mem::size_of,
    os::windows::fs::MetadataExt,
    path::Path,
    ptr::{self, null_mut},
};
use windows_sys::Win32::{
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GdiFlush, HBITMAP, HDC, HGDIOBJ, SelectObject,
    },
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, GetDriveTypeW},
    System::WindowsProgramming::DRIVE_FIXED,
    UI::{
        Shell::ExtractIconExW,
        WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON},
    },
};

const SIDE: usize = 32;
const BYTES: usize = SIDE * SIDE * 4;

// DisplayIcon may include spaces, embedded commas, and a signed resource index.
// Only ordinary drive-absolute paths qualify. Reject UNC, devices, alternate
// streams and components that Windows might normalize into a different path.
fn icon_spec(value: &str) -> Option<(&Path, i32)> {
    let value = value.trim();
    let (file, index) = value
        .rsplit_once(',')
        .and_then(|(name, n)| Some((name.trim(), n.trim().parse::<i32>().ok()?)))
        .unwrap_or((value, 0));
    let file = file
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(file);
    if !matches!(
        file.as_bytes(),
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]
    ) || file[3..].contains([':', '/', '"', '\0'])
        || file[3..]
            .split('\\')
            .any(|s| s.is_empty() || s.ends_with(['.', ' ']))
        || index == i32::MIN
    {
        return None;
    }
    let path = Path::new(file);
    let ext = path.extension()?.to_str()?;
    ["exe", "ico", "dll"]
        .iter()
        .any(|kind| ext.eq_ignore_ascii_case(kind))
        .then_some((path, index))
}

pub fn load(app: &Program) -> Option<ColorImage> {
    let (path, index) = icon_spec(&app.icon)?;
    let file: Vec<u16> = path.to_str()?.encode_utf16().chain([0]).collect();
    let drive = [file[0], file[1], file[2], 0];
    // SAFETY: icon_spec guarantees a full drive prefix, terminated above.
    if unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED {
        return None;
    }
    // Check each parent before descending so a junction cannot silently
    // redirect a local-looking icon path onto a network share.
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = fs::symlink_metadata(part).ok()?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || (part == path && !meta.is_file())
        {
            return None;
        }
    }

    let mut handles = Handles::default();
    // SAFETY: the input is a NUL-terminated local path and we request exactly
    // one large icon. Handles owns the resources even on early returns.
    unsafe {
        if ExtractIconExW(file.as_ptr(), index, &mut handles.icon, null_mut(), 1) != 1
            || handles.icon.is_null()
        {
            return None;
        }
        handles.dc = CreateCompatibleDC(null_mut());
        if handles.dc.is_null() {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIDE as i32,
                biHeight: -(SIDE as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        handles.bitmap =
            CreateDIBSection(handles.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if handles.bitmap.is_null() || bits.is_null() {
            return None;
        }
        handles.previous = SelectObject(handles.dc, handles.bitmap);
        if handles.previous.is_null() {
            return None;
        }

        // At 32 bits per pixel each row is DWORD aligned. GdiFlush ensures
        // drawing is complete before we read the DIB or reuse its storage.
        let render = |background: u8| {
            let mut pixels = [0; BYTES];
            ptr::write_bytes(bits.cast::<u8>(), background, BYTES);
            if DrawIconEx(
                handles.dc,
                0,
                0,
                handles.icon,
                SIDE as i32,
                SIDE as i32,
                0,
                null_mut(),
                DI_NORMAL,
            ) == 0
                || GdiFlush() == 0
            {
                return None;
            }
            ptr::copy_nonoverlapping(bits.cast::<u8>(), pixels.as_mut_ptr(), BYTES);
            Some(pixels)
        };
        let mut rgba = render(0)?;
        composite(&mut rgba, &render(255)?);
        if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            return None;
        }
        Some(ColorImage::from_rgba_premultiplied([SIDE, SIDE], &rgba))
    }
}

// Drawing over black gives premultiplied color. The difference against
// white reveals transparency even for legacy icons with a separate mask.
fn composite(black: &mut [u8], white: &[u8]) {
    for (pixel, light) in black
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(white.as_chunks::<4>().0)
    {
        pixel[3] = 255 - light[1].saturating_sub(pixel[1]);
        pixel.swap(0, 2); // BGRA to RGBA
    }
}

#[derive(Default)]
struct Handles {
    icon: HICON,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}

impl Drop for Handles {
    fn drop(&mut self) {
        // SAFETY: each non-null handle was created on this thread. The old
        // bitmap belongs to the DC and must be reselected before deletion.
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quoted_paths_and_resource_ids() {
        assert_eq!(
            icon_spec(r#""C:\Program Files\A, B\app.EXE", -42"#),
            Some((Path::new(r"C:\Program Files\A, B\app.EXE"), -42))
        );
        assert_eq!(
            icon_spec(r"D:\data\one,two.ico"),
            Some((Path::new(r"D:\data\one,two.ico"), 0))
        );
    }

    #[test]
    fn rejects_remote_relative_and_ambiguous_sources() {
        for value in [
            r"\\host\share\app.exe",
            r"\\?\C:\app.exe",
            r"C:app.exe",
            r"C:\a\..\app.exe",
            r"C:\a.exe:other.ico",
            r"C:\app.exe --run",
            r"C:\app.url",
            "C:\\app\0.exe",
        ] {
            assert!(icon_spec(value).is_none(), "{value:?}");
        }
    }

    #[test]
    fn reconstructs_color_and_mask() {
        let mut black = [12, 23, 100, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        composite(
            &mut black,
            &[139, 150, 227, 0, 255, 255, 255, 0, 0, 0, 0, 0],
        );
        assert_eq!(black, [100, 23, 12, 128, 0, 0, 0, 0, 0, 0, 0, 255]);
    }

    #[test]
    fn can_read_a_windows_system_icon() {
        let app = Program {
            icon: format!(
                r"{}\System32\shell32.dll,0",
                std::env::var("SystemRoot").unwrap()
            ),
            ..Default::default()
        };
        let image = load(&app).expect("Windows shell icon");
        assert_eq!(image.size, [SIDE, SIDE]);
        assert!(image.pixels.iter().any(|color| color.a() > 0));
    }
}
