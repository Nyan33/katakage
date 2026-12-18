use crate::{
    css::Color,
    font, font_fallback,
    layout::{Op, Rect, Scene},
};
fn blend(fg: u8, bg: u8, alpha: u32) -> u8 {
    ((u32::from(fg) * alpha + u32::from(bg) * (255 - alpha) + 127) / 255) as u8
}
fn coverage(x: i32, y: i32, w: i32, h: i32, r: i32) -> u32 {
    if x < 0 || y < 0 || x >= w || y >= h {
        return 0;
    }
    if r <= 0 {
        return 255;
    }
    let dx = r as f32 - (x.min(w - 1 - x) as f32 + 0.5);
    let dy = r as f32 - (y.min(h - 1 - y) as f32 + 0.5);
    if dx <= 0. || dy <= 0. {
        return 255;
    }
    ((r as f32 + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.) * 255.).round() as u32
}
pub struct Surface {
    pub width: usize,
    pub height: usize,
    pub bytes: Vec<u8>,
}
impl Surface {
    pub fn render(sc: &Scene, height: i32, scroll: i32) -> Self {
        Self::render_mode(sc, height, scroll, true)
    }
    fn render_mode(sc: &Scene, height: i32, scroll: i32, indexed: bool) -> Self {
        let h = height.clamp(1, 4096) as usize;
        let w = sc.width.clamp(1, 4096) as usize;
        let mut out = Self {
            width: w,
            height: h,
            bytes: vec![255; w * h * 3],
        };
        if let Some(c) = sc.canvas {
            out.rect(
                Rect {
                    x: 0,
                    y: 0,
                    w: w as i32,
                    h: h as i32,
                },
                c,
            );
        }
        let off = scroll.clamp(0, (sc.height - h as i32).max(0));
        let mut draw = |op: &Op| match op {
            Op::Rect(r, c) => out.rect(Rect { y: r.y - off, ..*r }, *c),
            Op::Frame {
                rect,
                fill,
                stroke,
                thickness,
                radius,
            } => {
                out.frame(
                    Rect {
                        y: rect.y - off,
                        ..*rect
                    },
                    *fill,
                    *stroke,
                    *thickness,
                    *radius,
                );
            }
            Op::Image(r, img) => {
                let r = Rect { y: r.y - off, ..*r };
                for y in r.y.max(0)..(r.y + r.h).min(h as i32) {
                    for x in r.x.max(0)..(r.x + r.w).min(w as i32) {
                        let pixel = ((y - r.y) as usize * img.height / r.h as usize) * img.width
                            + (x - r.x) as usize * img.width / r.w as usize;
                        let src = &img.rgb[pixel * 3..pixel * 3 + 3];
                        let dst = ((y as usize) * w + x as usize) * 3;
                        let a = img.alpha.as_ref().map_or(255, |a| u32::from(a[pixel]));
                        if a == 255 {
                            out.bytes[dst..dst + 3].copy_from_slice(src);
                        } else if a != 0 {
                            for (k, &c) in src.iter().enumerate() {
                                out.bytes[dst + k] = blend(c, out.bytes[dst + k], a);
                            }
                        }
                    }
                }
            }
            Op::Text {
                rect,
                baseline,
                text,
                style,
            } => {
                let base = baseline - off;
                if base + style.font < 0 || base - style.font > h as i32 {
                    return;
                }
                if font_fallback::requires_shape(text) {
                    let run = font_fallback::shape(text, style.font);
                    for placed in run.glyphs {
                        out.paint_glyph(
                            placed.glyph,
                            rect.x + placed.x,
                            base - placed.y,
                            style.font,
                            style.color,
                        );
                    }
                } else {
                    let mut x = rect.x;
                    for c in text.chars() {
                        out.letter(c, x, base, style.font, style.color);
                        x += font::advance(c, style.font)
                    }
                }
                if style.underline {
                    out.rect(
                        Rect {
                            x: rect.x,
                            y: base + 2,
                            w: rect.w,
                            h: (style.font / 16).max(1),
                        },
                        style.color,
                    )
                }
            }
        };
        if let Some(bands) = sc.bands.as_ref().filter(|_| indexed) {
            for index in bands.visible(off, h as i32) {
                draw(&sc.ops[index]);
            }
        } else {
            for op in &sc.ops {
                draw(op);
            }
        }
        out
    }
    /// Decorate the current frame at the document positions returned by Scene::find.
    pub fn highlight(&mut self, matches: &[crate::TextMatch], document_height: i32, scroll: i32) {
        let at = scroll.clamp(0, (document_height - self.height as i32).max(0));
        for m in matches {
            for r in &m.bounds {
                let y = r.y - at;
                for dy in y.max(0)..(y + r.h).min(self.height as i32) {
                    for dx in r.x.max(0)..(r.x + r.w).min(self.width as i32) {
                        let i = 3 * (dy as usize * self.width + dx as usize);
                        for (k, c) in [214, 80, 121].into_iter().enumerate() {
                            self.bytes[i + k] = blend(c, self.bytes[i + k], 58);
                        }
                    }
                }
            }
        }
    }
    fn frame(
        &mut self,
        rect: Rect,
        fill: Option<Color>,
        stroke: Option<Color>,
        thickness: i32,
        radius: i32,
    ) {
        let max_radius = rect.w.min(rect.h) / 2;
        let r = radius.clamp(0, max_radius.max(0));
        let b = if stroke.is_some() {
            thickness.clamp(0, max_radius.max(0))
        } else {
            0
        };
        for y in rect.y.max(0)..(rect.y + rect.h).min(self.height as i32) {
            for x in rect.x.max(0)..(rect.x + rect.w).min(self.width as i32) {
                let dx = x - rect.x;
                let dy = y - rect.y;
                let a = coverage(dx, dy, rect.w, rect.h, r);
                if a == 0 {
                    continue;
                }
                let inner = if b > 0 {
                    coverage(
                        dx - b,
                        dy - b,
                        rect.w - 2 * b,
                        rect.h - 2 * b,
                        (r - b).max(0),
                    )
                    .min(a)
                } else {
                    a
                };
                let c = fill.map_or(0, |_| inner);
                let d = stroke.map_or(0, |_| a - inner);
                let f = fill.map(|v| [v.0, v.1, v.2]).unwrap_or([0; 3]);
                let s = stroke.map(|v| [v.0, v.1, v.2]).unwrap_or([0; 3]);
                let off = (y as usize * self.width + x as usize) * 3;
                for k in 0..3 {
                    self.bytes[off + k] = ((c * u32::from(f[k])
                        + d * u32::from(s[k])
                        + (255 - c - d) * u32::from(self.bytes[off + k])
                        + 127)
                        / 255) as u8;
                }
            }
        }
    }
    fn rect(&mut self, r: Rect, c: Color) {
        for y in r.y.max(0)..(r.y + r.h).min(self.height as i32) {
            for x in r.x.max(0)..(r.x + r.w).min(self.width as i32) {
                let i = (y as usize * self.width + x as usize) * 3;
                self.bytes[i..i + 3].copy_from_slice(&[c.0, c.1, c.2]);
            }
        }
    }
    fn paint_glyph(&mut self, id: u16, x: i32, baseline: i32, size: i32, ink: Color) {
        let bitmap = font_fallback::bitmap(id, size);
        let m = bitmap.metrics;
        let left = x + m.xmin;
        let top = baseline - m.ymin - m.height as i32;
        for dy in top.max(0)..(top + m.height as i32).min(self.height as i32) {
            for dx in left.max(0)..(left + m.width as i32).min(self.width as i32) {
                let a =
                    u32::from(bitmap.mask[(dy - top) as usize * m.width + (dx - left) as usize]);
                if a == 0 {
                    continue;
                }
                let i = (dy as usize * self.width + dx as usize) * 3;
                for (k, c) in [ink.0, ink.1, ink.2].iter().copied().enumerate() {
                    self.bytes[i + k] = blend(c, self.bytes[i + k], a);
                }
            }
        }
    }
    fn letter(&mut self, ch: char, x: i32, base: i32, size: i32, color: Color) {
        let g = font::glyph(ch);
        if g.w == 0 || g.h == 0 {
            return;
        }
        let scale = size as f32 / 48.0;
        let left = x as f32 + g.left as f32 * scale;
        let top = base as f32 + g.top as f32 * scale;
        for dy in (top.floor() as i32).max(0)
            ..((top + g.h as f32 * scale).ceil() as i32).min(self.height as i32)
        {
            for dx in (left.floor() as i32).max(0)
                ..((left + g.w as f32 * scale).ceil() as i32).min(self.width as i32)
            {
                let gx = (dx as f32 + 0.5 - left) / scale - 0.5;
                let gy = (dy as f32 + 0.5 - top) / scale - 0.5;
                let (ix, iy) = (gx.floor() as i32, gy.floor() as i32);
                let (tx, ty) = (gx - ix as f32, gy - iy as f32);
                let sample = |i: i32, j: i32| {
                    if i < 0 || j < 0 || i >= g.w as i32 || j >= g.h as i32 {
                        0.0
                    } else {
                        g.mask[j as usize * g.w + i as usize] as f32
                    }
                };
                let a = ((sample(ix, iy) * (1. - tx) + sample(ix + 1, iy) * tx) * (1. - ty)
                    + (sample(ix, iy + 1) * (1. - tx) + sample(ix + 1, iy + 1) * tx) * ty)
                    .round() as u32;
                let off = (dy as usize * self.width + dx as usize) * 3;
                for (k, c) in [color.0, color.1, color.2].iter().enumerate() {
                    self.bytes[off + k] =
                        ((u32::from(*c) * a + u32::from(self.bytes[off + k]) * (255 - a) + 127)
                            / 255) as u8
                }
            }
        }
    }
    pub fn ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.extend_from_slice(&self.bytes);
        out
    }
    pub fn png(&self) -> Vec<u8> {
        use std::sync::OnceLock;
        static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
        let tab = TABLE.get_or_init(|| {
            let mut table = [0; 256];
            for (n, slot) in table.iter_mut().enumerate() {
                let mut v = n as u32;
                for _ in 0..8 {
                    v = if v & 1 == 1 {
                        (v >> 1) ^ 0xedb88320
                    } else {
                        v >> 1
                    }
                }
                *slot = v
            }
            table
        });
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |tag: &[u8; 4], d: &[u8]| {
            let mut crc = !0u32;
            out.extend_from_slice(&(d.len() as u32).to_be_bytes());
            out.extend_from_slice(tag);
            out.extend_from_slice(d);
            for b in tag.iter().chain(d) {
                crc = (crc >> 8) ^ tab[((crc as u8) ^ b) as usize]
            }
            out.extend_from_slice(&(!crc).to_be_bytes());
        };
        let mut hdr = (self.width as u32).to_be_bytes().to_vec();
        hdr.extend((self.height as u32).to_be_bytes());
        hdr.extend([8, 2, 0, 0, 0]);
        chunk(b"IHDR", &hdr);
        let mut pixels = Vec::with_capacity(self.bytes.len() + self.height);
        for row in self.bytes.chunks(self.width * 3) {
            pixels.push(0);
            pixels.extend_from_slice(row)
        }
        let (mut a, mut b) = (1u32, 0u32);
        let mut z = vec![0x78, 0x01];
        let mut it = pixels.chunks(65535).peekable();
        while let Some(v) = it.next() {
            z.push(it.peek().is_none() as u8);
            let n = v.len() as u16;
            z.extend(n.to_le_bytes());
            z.extend((!n).to_le_bytes());
            z.extend_from_slice(v);
            for &p in v {
                a = (a + u32::from(p)) % 65521;
                b = (b + a) % 65521
            }
        }
        z.extend(((b << 16) | a).to_be_bytes());
        chunk(b"IDAT", &z);
        chunk(b"IEND", &[]);
        out
    }
}

#[cfg(test)]
mod culling_tests {
    use super::*;
    use crate::{dom::Document, layout::layout};
    use std::path::Path;
    #[test]
    fn scrolling_an_indexed_document_does_not_change_any_pixels() {
        let chunks=(0..440).map(|i|format!("<section class='card'><p>Local record {i}</p><p><a href='index.html'>Read detail</a></p></section>")).collect::<String>();
        let doc=Document::parse(&format!("<style>body{{background:#eee}}.card{{border-radius:8px;border:1px solid #222;background:#ecc}}p{{margin:2px}}</style>{chunks}")).unwrap();
        let scene = layout(
            &doc,
            440,
            Path::new("fixtures"),
            Path::new("fixtures/index.html"),
        );
        assert!(scene.height > 20000);
        assert!(scene.bands.as_ref().unwrap().visible(768, 392).len() * 8 < scene.ops.len());
        for off in [0, 255, 256, 257, 1000, 7999, i32::MAX] {
            assert_eq!(
                Surface::render_mode(&scene, 392, off, true).bytes,
                Surface::render_mode(&scene, 392, off, false).bytes,
                "scroll={off}"
            );
        }
    }
}
