//! Software painter for egui's premultiplied sRGBA meshes. Present strips of
//! the image as opaque, top-down BGRA without retaining a window-sized surface.
use egui::{
    ClippedPrimitive, Color32, ImageData, Pos2, TextureId, TexturesDelta,
    epaint::{ImageDelta, Primitive, Vertex},
    pos2,
};
use std::{collections::HashMap, ops::Range, sync::Arc};

const BAND_ROWS: usize = 64;

// Each glyph coverage value expands to (a, a, a, a) in egui's font atlas.
// Store only one channel, after egui's own coverage correction.
enum Pixels {
    Font(Vec<u8>),
    Color(Vec<Color32>),
}

struct Texture {
    size: [usize; 2],
    pixels: Pixels,
}

impl Texture {
    fn new(image: ImageData) -> Self {
        let size = image.size();
        let pixels = match image {
            ImageData::Font(font) => Pixels::Font(font.srgba_pixels(None).map(|c| c.a()).collect()),
            ImageData::Color(image) => Pixels::Color(Arc::unwrap_or_clone(image).pixels),
        };
        Self { size, pixels }
    }

    #[inline]
    fn texel(&self, index: usize) -> Color32 {
        match &self.pixels {
            Pixels::Color(pixels) => pixels[index],
            Pixels::Font(mask) => {
                let a = mask[index];
                Color32::from_rgba_premultiplied(a, a, a, a)
            }
        }
    }

    fn patch(&mut self, [x, y]: [usize; 2], update: Texture) {
        let [w, h] = update.size;
        let [stride, rows] = self.size;
        if x.saturating_add(w) > stride || y.saturating_add(h) > rows {
            return;
        }
        // egui's font atlas and icon updates keep their original format.
        fn copy<T: Copy>(dst: &mut [T], src: &[T], stride: usize, width: usize) {
            for (row, src) in src.chunks_exact(width).enumerate() {
                let start = row * stride;
                dst[start..start + width].copy_from_slice(src);
            }
        }
        let offset = y * stride + x;
        match (&mut self.pixels, update.pixels) {
            (Pixels::Font(dst), Pixels::Font(src)) => copy(&mut dst[offset..], &src, stride, w),
            (Pixels::Color(dst), Pixels::Color(src)) => copy(&mut dst[offset..], &src, stride, w),
            _ => debug_assert!(false, "texture patch format changed"),
        }
    }
}

#[derive(Default)]
pub(crate) struct Painter {
    textures: HashMap<TextureId, Texture>,
    pixels: Vec<u32>,
}

impl Painter {
    pub(crate) fn paint_bands(
        &mut self,
        [width, height]: [usize; 2],
        pixels_per_point: f32,
        clear: Color32,
        primitives: &[ClippedPrimitive],
        textures: TexturesDelta,
        mut emit: impl FnMut(usize, &[u32]),
    ) {
        for (id, delta) in textures.set {
            self.update_texture(id, delta);
        }
        if width > 0 {
            for y in (0..height).step_by(BAND_ROWS) {
                let end = (y + BAND_ROWS).min(height);
                self.paint_band(width, y..end, pixels_per_point, clear, primitives);
                emit(y, &self.pixels);
            }
        }
        for id in textures.free {
            self.textures.remove(&id);
        }
    }

    fn paint_band(
        &mut self,
        width: usize,
        rows: Range<usize>,
        pixels_per_point: f32,
        clear: Color32,
        primitives: &[ClippedPrimitive],
    ) {
        self.pixels.clear();
        self.pixels.resize(rows.len() * width, opaque(clear));
        let px = |p: f32| (p * pixels_per_point).round() as usize;
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else {
                continue;
            };
            let clip = primitive.clip_rect;
            let top = px(clip.min.y).max(rows.start);
            let bottom = px(clip.max.y).min(rows.end);
            if top >= bottom {
                continue;
            }
            let Some(texture) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let mut canvas = Canvas {
                pixels: &mut self.pixels,
                stride: width,
                origin_y: rows.start,
                left: px(clip.min.x),
                right: px(clip.max.x).min(width),
                top,
                bottom,
                texture,
            };
            if canvas.left >= canvas.right {
                continue;
            }
            let vertex = |index: u32| {
                let mut v = mesh.vertices[index as usize];
                v.pos = v.pos * pixels_per_point;
                v.uv = pos2(
                    v.uv.x * texture.size[0] as f32 - 0.5,
                    v.uv.y * texture.size[1] as f32 - 0.5,
                );
                v
            };
            let y = |i: u32| mesh.vertices[i as usize].pos.y * pixels_per_point;
            let mut triangles = mesh.triangles().peekable();
            while let Some([i, j, k]) = triangles.next() {
                // Large batched meshes can include several pages of text.
                // Skip off-band triangles before doing any texture work.
                let (yi, yj, yk) = (y(i), y(j), y(k));
                if yi.max(yj).max(yk) <= top as f32 || yi.min(yj).min(yk) >= bottom as f32 {
                    continue;
                }
                let (a, b, c) = (vertex(i), vertex(j), vertex(k));
                // egui's glyphs and icons use Mesh::add_rect_with_uv.
                if let Some(&[l, m, n]) = triangles.peek()
                    && l == k
                    && m == j
                    && canvas.quad(a, b, c, vertex(n))
                {
                    triangles.next();
                } else {
                    canvas.triangle(a, b, c);
                }
            }
        }
    }

    fn update_texture(&mut self, id: TextureId, delta: ImageDelta) {
        let image = Texture::new(delta.image);
        let [w, h] = image.size;
        if w == 0 || h == 0 {
            return;
        }
        if let Some(pos) = delta.pos {
            if let Some(target) = self.textures.get_mut(&id) {
                target.patch(pos, image);
            }
        } else {
            self.textures.insert(id, image);
        }
    }
}

#[inline]
fn opaque(c: Color32) -> u32 {
    u32::from_le_bytes([c.b(), c.g(), c.r(), 255])
}

#[inline]
fn blend(pixel: &mut u32, src: Color32) {
    if src.a() == 255 {
        *pixel = opaque(src);
    } else if src != Color32::TRANSPARENT {
        let [b, g, r, _] = pixel.to_le_bytes();
        *pixel = opaque(Color32::from_rgb(r, g, b).blend(src));
    }
}

#[inline]
fn fill(row: &mut [u32], color: Color32) {
    if color.a() == 255 {
        row.fill(opaque(color));
    } else {
        for dst in row {
            blend(dst, color);
        }
    }
}

// The app uses linear filtering and clamp-to-edge on all its textures.
// Positions are in texels, where 0.0 is the center of the first texel.
#[inline]
fn sample(image: &Texture, p: Pos2) -> Color32 {
    let [w, h] = image.size;
    let x = p.x.clamp(0., (w - 1) as f32);
    let y = p.y.clamp(0., (h - 1) as f32);
    let i = x as usize + y as usize * w;
    let dx = x - x as usize as f32;
    let dy = y - y as usize as f32;
    let row = |index| {
        let a = image.texel(index);
        if dx == 0. {
            a
        } else {
            a.lerp_to_gamma(image.texel(index + 1), dx)
        }
    };
    let top = row(i);
    if dy == 0. {
        top
    } else {
        top.lerp_to_gamma(row(i + w), dy)
    }
}

struct Canvas<'a> {
    pixels: &'a mut [u32],
    stride: usize,
    // All edge equations and UV interpolation use window coordinates. Only
    // convert to band-relative coordinates when indexing the output row.
    origin_y: usize,
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
    texture: &'a Texture,
}

// Pixel centers inside [start, end) belong to the shape. Using the same
// conversion for both edges avoids cracks and double alpha on shared edges.
#[inline]
fn edge(p: f32) -> usize {
    (p - 0.5).ceil() as usize
}

impl Canvas<'_> {
    fn quad(&mut self, a: Vertex, b: Vertex, c: Vertex, d: Vertex) -> bool {
        if a.pos.x >= d.pos.x
            || a.pos.y >= d.pos.y
            || b.pos != pos2(d.pos.x, a.pos.y)
            || c.pos != pos2(a.pos.x, d.pos.y)
            || b.uv != pos2(d.uv.x, a.uv.y)
            || c.uv != pos2(a.uv.x, d.uv.y)
            || a.color != b.color
            || a.color != c.color
            || a.color != d.color
        {
            return false;
        }
        let left = edge(a.pos.x).max(self.left);
        let right = edge(d.pos.x).min(self.right);
        if left >= right {
            return true;
        }
        let slope = (d.uv - a.uv) / (d.pos - a.pos);
        let u = a.uv.x + (left as f32 + 0.5 - a.pos.x) * slope.x;
        for y in edge(a.pos.y).max(self.top)..edge(d.pos.y).min(self.bottom) {
            let start = (y - self.origin_y) * self.stride;
            let row = &mut self.pixels[start + left..start + right];
            let v = a.uv.y + (y as f32 + 0.5 - a.pos.y) * slope.y;
            if a.uv == d.uv {
                fill(row, a.color * sample(self.texture, a.uv));
            } else if slope.x == 1.
                && u >= 0.
                && u.fract() == 0.
                && (u as usize).saturating_add(row.len()) <= self.texture.size[0]
                && v >= 0.
                && v.fract() == 0.
                && (v as usize) < self.texture.size[1]
            {
                // Most text maps one-to-one onto the font atlas.
                let first = v as usize * self.texture.size[0] + u as usize;
                match &self.texture.pixels {
                    Pixels::Font(mask) => {
                        for (dst, &alpha) in row.iter_mut().zip(&mask[first..]) {
                            if alpha > 0 {
                                blend(dst, a.color.gamma_multiply_u8(alpha));
                            }
                        }
                    }
                    Pixels::Color(pixels) => {
                        for (dst, &src) in row.iter_mut().zip(&pixels[first..]) {
                            blend(dst, a.color * src);
                        }
                    }
                }
            } else {
                for (x, dst) in row.iter_mut().enumerate() {
                    let texel = sample(self.texture, pos2(u + x as f32 * slope.x, v));
                    blend(dst, a.color * texel);
                }
            }
        }
        true
    }

    fn triangle(&mut self, mut a: Vertex, mut b: Vertex, mut c: Vertex) {
        // Evaluate each shared edge in increasing y, regardless of winding.
        if a.pos.y > b.pos.y {
            std::mem::swap(&mut a, &mut b);
        }
        if b.pos.y > c.pos.y {
            std::mem::swap(&mut b, &mut c);
        }
        if a.pos.y > b.pos.y {
            std::mem::swap(&mut a, &mut b);
        }
        let ab = b.pos - a.pos;
        let ac = c.pos - a.pos;
        let determinant = ab.x * ac.y - ac.x * ab.y;
        if determinant == 0. || !determinant.is_finite() {
            return;
        }
        let fixed_uv = a.uv == b.uv && a.uv == c.uv;
        let fixed_color = a.color == b.color && a.color == c.color;
        let texel = if fixed_uv {
            sample(self.texture, a.uv)
        } else {
            Color32::WHITE
        };
        for y in edge(a.pos.y).max(self.top)..edge(c.pos.y).min(self.bottom) {
            let py = y as f32 + 0.5;
            let cross = |v: Vertex, w: Vertex| {
                let d = w.pos - v.pos;
                edge(v.pos.x + (py - v.pos.y) * d.x / d.y)
            };
            let end = cross(a, c);
            let side = if py < b.pos.y {
                cross(a, b)
            } else {
                cross(b, c)
            };
            let left = end.min(side).max(self.left);
            let right = end.max(side).min(self.right);
            if left >= right {
                continue;
            }
            let start = (y - self.origin_y) * self.stride;
            let row = &mut self.pixels[start + left..start + right];
            if fixed_uv && fixed_color {
                fill(row, a.color * texel);
                continue;
            }
            let dy = py - a.pos.y;
            for (i, dst) in row.iter_mut().enumerate() {
                let dx = (left + i) as f32 + 0.5 - a.pos.x;
                let wb = (dx * ac.y - dy * ac.x) / determinant;
                let wc = (dy * ab.x - dx * ab.y) / determinant;
                let color = if fixed_color {
                    a.color
                } else {
                    let ch = |j: usize| {
                        (a.color[j] as f32 * (1. - wb - wc)
                            + b.color[j] as f32 * wb
                            + c.color[j] as f32 * wc
                            + 0.5) as u8
                    };
                    Color32::from_rgba_premultiplied(ch(0), ch(1), ch(2), ch(3))
                };
                let texture_color = if fixed_uv {
                    texel
                } else {
                    sample(self.texture, a.uv + (b.uv - a.uv) * wb + (c.uv - a.uv) * wc)
                };
                blend(dst, color * texture_color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{ColorImage, FontImage, Mesh, Rect, TextureOptions};

    impl Painter {
        fn paint(
            &mut self,
            size: [usize; 2],
            pixels_per_point: f32,
            clear: Color32,
            primitives: &[ClippedPrimitive],
            textures: TexturesDelta,
        ) -> Vec<u32> {
            let mut result = Vec::new();
            self.paint_bands(
                size,
                pixels_per_point,
                clear,
                primitives,
                textures,
                |y, band| {
                    assert_eq!(result.len(), y * size[0]);
                    result.extend_from_slice(band);
                },
            );
            result
        }
    }

    fn scene(mesh: Mesh, clip_rect: Rect) -> [ClippedPrimitive; 1] {
        [ClippedPrimitive {
            clip_rect,
            primitive: Primitive::Mesh(mesh),
        }]
    }

    fn texture(image: impl Into<ImageData>) -> TexturesDelta {
        TexturesDelta {
            set: vec![(
                TextureId::default(),
                ImageDelta::full(image, TextureOptions::LINEAR),
            )],
            free: Vec::new(),
        }
    }

    #[test]
    fn strips_match_a_single_pass_across_fractional_edges_and_the_last_short_strip() {
        let mut mesh = Mesh::default();
        mesh.add_rect_with_uv(
            Rect::from_min_max(pos2(-2.5, 0.25), pos2(13.5, 119.5)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        mesh.colored_vertex(pos2(1., 0.), Color32::RED);
        mesh.colored_vertex(pos2(10., 35.5), Color32::BLUE);
        mesh.colored_vertex(pos2(3., 117.2), Color32::TRANSPARENT);
        mesh.add_triangle(4, 5, 6);
        let scene = scene(mesh, Rect::from_min_max(pos2(1., 4.), pos2(15., 106.)));
        let mut image = ColorImage::new([2, 2], Color32::WHITE);
        image.pixels[2] = Color32::BLACK;
        let mut painter = Painter::default();
        let size = [18, BAND_ROWS * 2 + 7];
        let mut joined = Vec::new();
        let mut strips = Vec::new();
        painter.paint_bands(
            size,
            1.25,
            Color32::GREEN,
            &scene,
            texture(image),
            |y, pixels| {
                strips.push((y, pixels.len() / size[0]));
                joined.extend_from_slice(pixels);
            },
        );
        assert_eq!(
            strips,
            [(0, BAND_ROWS), (BAND_ROWS, BAND_ROWS), (2 * BAND_ROWS, 7)]
        );
        assert!(painter.pixels.capacity() <= size[0] * BAND_ROWS);
        painter.paint_band(size[0], 0..size[1], 1.25, Color32::GREEN, &scene);
        assert_eq!(joined, painter.pixels);
    }

    #[test]
    fn font_mask_matches_egui_rgba_at_native_and_scaled_sizes() {
        let font = FontImage {
            size: [3, 2],
            pixels: vec![0., 0.25, 0.75, 0.1, 0.5, 1.],
        };
        let colors = ColorImage {
            size: font.size,
            pixels: font.srgba_pixels(None).collect(),
        };
        let mut mesh = Mesh::default();
        mesh.add_rect_with_uv(
            Rect::from_min_max(Pos2::ZERO, pos2(3., 2.)),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::from_rgb(83, 71, 207),
        );
        let scene = scene(mesh, Rect::EVERYTHING);
        for scale in [1., 1.75] {
            let mut painter = Painter::default();
            let masked =
                painter.paint([6, 4], scale, Color32::WHITE, &scene, texture(font.clone()));
            let rgba = painter.paint(
                [6, 4],
                scale,
                Color32::WHITE,
                &scene,
                texture(colors.clone()),
            );
            assert_eq!(masked, rgba);
        }
    }

    #[test]
    fn clips_in_physical_pixels_and_packs_bgra() {
        let mut painter = Painter::default();
        let mut mesh = Mesh::default();
        mesh.add_colored_rect(
            Rect::from_min_max(Pos2::ZERO, pos2(2., 2.)),
            Color32::from_rgb(42, 52, 63),
        );
        let clip = Rect::from_min_max(pos2(0.5, 0.5), pos2(1.5, 1.5));
        let tex = texture(ColorImage::new([1, 1], Color32::WHITE));
        let image = painter.paint([4, 4], 2., Color32::BLACK, &scene(mesh, clip), tex);
        for (i, &pixel) in image.iter().enumerate() {
            let inside = matches!(i, 5 | 6 | 9 | 10);
            assert_eq!(pixel, if inside { 0xff2a343f } else { 0xff000000 });
        }
    }

    #[test]
    fn partial_font_updates_are_visible_before_free() {
        let mut painter = Painter::default();
        let mut mesh = Mesh::default();
        let rect = Rect::from_min_max(Pos2::ZERO, pos2(2., 2.));
        mesh.add_rect_with_uv(
            rect,
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::RED,
        );
        let scene = scene(mesh, Rect::EVERYTHING);
        let tex = texture(FontImage::new([2, 2]));
        let image = painter.paint([2, 2], 1., Color32::BLACK, &scene, tex);
        assert_eq!(image, &[0xff000000; 4]);
        let mut patch = FontImage::new([1, 2]);
        patch.pixels[1] = 1.;
        let id = TextureId::default();
        let tex = TexturesDelta {
            set: vec![(
                id,
                ImageDelta::partial([1, 0], patch, TextureOptions::LINEAR),
            )],
            free: vec![id],
        };
        let image = painter.paint([2, 2], 1., Color32::BLACK, &scene, tex);
        assert_eq!(image, &[0xff000000, 0xff000000, 0xff000000, 0xffff0000]);
        assert!(painter.textures.is_empty());
    }

    #[test]
    fn linear_texture_sampling_clamps_edges_and_blends_premultiplied_alpha() {
        let mut img = ColorImage::new([2, 2], Color32::TRANSPARENT);
        img.pixels[0] = Color32::RED;
        let img = Texture::new(img.into());
        assert_eq!(sample(&img, pos2(-0.5, -0.5)), Color32::RED);
        let color = sample(&img, pos2(0.5, 0.5));
        assert_eq!(color.to_array(), [64, 0, 0, 64]);
        let mut dst = opaque(Color32::BLUE);
        blend(&mut dst, color);
        assert_eq!(dst, 0xff4000bf);
    }

    #[test]
    fn triangles_share_each_pixel_exactly_once_for_both_windings() {
        let mut painter = Painter::default();
        let mut mesh = Mesh::default();
        let rect = Rect::from_min_max(Pos2::ZERO, pos2(3., 3.));
        mesh.add_colored_rect(rect, Color32::from_rgba_premultiplied(128, 0, 0, 128));
        // Use the other diagonal and reverse the winding of the second triangle.
        mesh.indices = vec![0, 1, 3, 0, 2, 3];
        let tex = texture(ColorImage::new([1, 1], Color32::WHITE));
        let image = painter.paint(
            [3, 3],
            1.,
            Color32::BLACK,
            &scene(mesh, Rect::EVERYTHING),
            tex,
        );
        assert_eq!(image, &[0xff800000; 9]);
    }

    #[test]
    fn triangle_interpolates_anti_aliased_edges() {
        let mut painter = Painter::default();
        let mut mesh = Mesh::default();
        mesh.colored_vertex(Pos2::ZERO, Color32::RED);
        mesh.colored_vertex(pos2(2., 0.), Color32::RED);
        mesh.colored_vertex(pos2(0., 2.), Color32::TRANSPARENT);
        mesh.add_triangle(0, 1, 2);
        let tex = texture(ColorImage::new([1, 1], Color32::WHITE));
        let image = painter.paint(
            [2, 2],
            1.,
            Color32::BLACK,
            &scene(mesh, Rect::EVERYTHING),
            tex,
        );
        assert_eq!(image, &[0xffbf0000, 0xff000000, 0xff000000, 0xff000000]);
    }
}
