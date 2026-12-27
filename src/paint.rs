//! Software painter for egui's premultiplied sRGBA meshes. The only full-size
//! surface is the opaque, top-down BGRA buffer presented to Windows.
use egui::{
    ClippedPrimitive, Color32, ColorImage, ImageData, Pos2, TextureId, TexturesDelta,
    epaint::{ImageDelta, Primitive, Vertex},
    pos2,
};
use std::{collections::HashMap, sync::Arc};

#[derive(Default)]
pub(crate) struct Painter {
    textures: HashMap<TextureId, ColorImage>,
    pixels: Vec<u32>,
}

impl Painter {
    pub(crate) fn paint(
        &mut self,
        [width, height]: [usize; 2],
        pixels_per_point: f32,
        clear: Color32,
        primitives: &[ClippedPrimitive],
        textures: TexturesDelta,
    ) -> &[u32] {
        for (id, delta) in textures.set {
            self.update_texture(id, delta);
        }
        let len = width * height;
        // Keep one allocation while repainting, but release a large maximized
        // window's backing store when returning to a much smaller window.
        if self.pixels.capacity() > len.saturating_mul(2) {
            self.pixels = Vec::new();
        }
        self.pixels.clear();
        self.pixels.resize(len, opaque(clear));
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else {
                continue;
            };
            let Some(texture) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let clip = primitive.clip_rect;
            let px = |p: f32| (p * pixels_per_point).round() as usize;
            let mut canvas = Canvas {
                pixels: &mut self.pixels,
                stride: width,
                left: px(clip.min.x),
                right: px(clip.max.x).min(width),
                top: px(clip.min.y),
                bottom: px(clip.max.y).min(height),
                texture,
            };
            if canvas.left >= canvas.right || canvas.top >= canvas.bottom {
                continue;
            }
            let vertex = |index: u32| {
                let mut v = mesh.vertices[index as usize];
                v.pos = v.pos * pixels_per_point;
                v.uv = pos2(
                    v.uv.x * texture.width() as f32 - 0.5,
                    v.uv.y * texture.height() as f32 - 0.5,
                );
                v
            };
            let mut triangles = mesh.triangles().peekable();
            while let Some([i, j, k]) = triangles.next() {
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
        for id in textures.free {
            self.textures.remove(&id);
        }
        &self.pixels
    }

    fn update_texture(&mut self, id: TextureId, delta: ImageDelta) {
        let image = match delta.image {
            ImageData::Color(img) => Arc::unwrap_or_clone(img),
            ImageData::Font(font) => ColorImage {
                size: font.size,
                pixels: font.srgba_pixels(None).collect(),
            },
        };
        let [w, h] = image.size;
        if w == 0 || h == 0 {
            return;
        }
        if let Some([x, y]) = delta.pos {
            if let Some(target) = self.textures.get_mut(&id)
                && x.saturating_add(w) <= target.width()
                && y.saturating_add(h) <= target.height()
            {
                for (row, src) in image.pixels.chunks_exact(w).enumerate() {
                    let start = (y + row) * target.width() + x;
                    target.pixels[start..start + w].copy_from_slice(src);
                }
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
fn sample(image: &ColorImage, p: Pos2) -> Color32 {
    let [w, h] = image.size;
    let x = p.x.clamp(0., (w - 1) as f32);
    let y = p.y.clamp(0., (h - 1) as f32);
    let i = x as usize + y as usize * w;
    let dx = x - x as usize as f32;
    let dy = y - y as usize as f32;
    let row = |index| {
        let a: Color32 = image.pixels[index];
        if dx == 0. {
            a
        } else {
            a.lerp_to_gamma(image.pixels[index + 1], dx)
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
    left: usize,
    right: usize,
    top: usize,
    bottom: usize,
    texture: &'a ColorImage,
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
            let start = y * self.stride;
            let row = &mut self.pixels[start + left..start + right];
            let v = a.uv.y + (y as f32 + 0.5 - a.pos.y) * slope.y;
            if a.uv == d.uv {
                fill(row, a.color * sample(self.texture, a.uv));
            } else if slope.x == 1.
                && u >= 0.
                && u.fract() == 0.
                && (u as usize).saturating_add(row.len()) <= self.texture.width()
                && v >= 0.
                && v.fract() == 0.
                && (v as usize) < self.texture.height()
            {
                // Most text maps one-to-one onto the font atlas.
                let first = v as usize * self.texture.width() + u as usize;
                for (dst, &src) in row.iter_mut().zip(&self.texture.pixels[first..]) {
                    if src != Color32::TRANSPARENT {
                        blend(dst, a.color * src);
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
            let start = y * self.stride;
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
    use egui::{FontImage, Mesh, Rect, TextureOptions};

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
