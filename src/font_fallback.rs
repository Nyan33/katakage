//! Bundled Unicode fallback font. Shaping is per run, not full paragraph bidi
//! or font fallback: the page engine still owns line flow and compositing.
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::OnceLock};
const FONT: &[u8] = include_bytes!("../assets/dejavu-sans-2.37.ttf");
fn rasterizer() -> &'static fontdue::Font {
    static FONT_RASTER: OnceLock<fontdue::Font> = OnceLock::new();
    FONT_RASTER.get_or_init(|| {
        fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default())
            .expect("validated bundled font")
    })
}
thread_local! {
 static FACE:rustybuzz::Face<'static>=rustybuzz::Face::from_slice(FONT,0).expect("validated bundled face");
 static MASKS:RefCell<HashMap<(u16,i32),Rc<Bitmap>>>=RefCell::new(HashMap::new());
}
pub(crate) struct Bitmap {
    pub(crate) metrics: fontdue::Metrics,
    pub(crate) mask: Vec<u8>,
}
pub(crate) fn bitmap(glyph: u16, size: i32) -> Rc<Bitmap> {
    MASKS.with(|storage| {
        let mut m = storage.borrow_mut();
        if let Some(b) = m.get(&(glyph, size)) {
            return b.clone();
        }
        // Keep the cache small and limited to immutable glyphs of the bundled face.
        if m.len() >= 1024 {
            m.clear();
        }
        let (metrics, mask) = rasterizer().rasterize_indexed(glyph, size as f32);
        let b = Rc::new(Bitmap { metrics, mask });
        m.insert((glyph, size), b.clone());
        b
    })
}
pub(crate) struct Placement {
    pub(crate) glyph: u16,
    pub(crate) x: i32,
    pub(crate) y: i32,
}
pub(crate) struct Run {
    pub(crate) glyphs: Vec<Placement>,
    pub(crate) width: i32,
    pub(crate) missing: usize,
}
pub(crate) fn requires_shape(s: &str) -> bool {
    s.chars().any(|c| !c.is_ascii() && c != '\u{a0}')
}
pub(crate) fn shape(s: &str, size: i32) -> Run {
    FACE.with(|face| {
        let mut input = rustybuzz::UnicodeBuffer::new();
        input.push_str(s);
        input.guess_segment_properties();
        let glyphs = rustybuzz::shape(face, &[], input);
        let scale = size as f32 / (face.units_per_em() as f32);
        let px = |u: i64| (u as f32 * scale).round() as i32;
        let mut at = 0i64;
        let mut result = Run {
            glyphs: Vec::with_capacity(glyphs.len()),
            width: 0,
            missing: 0,
        };
        for (g, i) in glyphs.glyph_infos().iter().zip(glyphs.glyph_positions()) {
            let mut id = g.glyph_id as u16;
            if id == 0 {
                result.missing += 1;
                id = rasterizer().lookup_glyph_index('?');
            }
            result.glyphs.push(Placement {
                glyph: id,
                x: px(at + i64::from(i.x_offset)),
                y: px(i64::from(i.y_offset)),
            });
            at += i64::from(i.x_advance);
        }
        result.width = px(at).max(0);
        result
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn some_unicode_runs_have_real_font_glyphs() {
        for s in ["café", "Кириллица", "Ελλάδα", "a\u{301}", "سلام"] {
            let r = shape(s, 24);
            assert!(r.width > 0);
            assert_eq!(r.missing, 0, "{s}");
            assert!(r
                .glyphs
                .iter()
                .any(|g| !bitmap(g.glyph, 24).mask.is_empty()));
        }
    }
}
