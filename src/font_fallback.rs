//! Non-ASCII glyph fallback for the independent local CPU renderer.
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::OnceLock};
use unicode_segmentation::UnicodeSegmentation;

mod cjk;
const FONT: &[u8] = include_bytes!("../assets/dejavu-sans-2.37.ttf");
const FIXTURE_JP: &[u8] = include_bytes!("../assets/katakage-local-japanese.otf");
fn rasterizer() -> &'static fontdue::Font {
    static FONT_RASTER: OnceLock<fontdue::Font> = OnceLock::new();
    FONT_RASTER.get_or_init(|| {
        fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default())
            .expect("validated bundled font")
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Slot {
    Base,
    Fixture,
    System,
}
thread_local! {
    static BASE:rustybuzz::Face<'static>=rustybuzz::Face::from_slice(FONT,0).expect("validated bundled face");
    static FIXTURE:rustybuzz::Face<'static>=rustybuzz::Face::from_slice(FIXTURE_JP,0).expect("validated fixture Japanese face");
    static SYSTEM:Option<rustybuzz::Face<'static>>=cjk::system_bytes().and_then(|b|rustybuzz::Face::from_slice(b,0));
    static MASKS:RefCell<HashMap<(Slot,u16,i32),Rc<Bitmap>>>=RefCell::new(HashMap::new());
}
pub(crate) struct Bitmap {
    pub(crate) metrics: fontdue::Metrics,
    pub(crate) mask: Vec<u8>,
}
#[derive(Clone, Copy)]
pub(crate) struct Glyph {
    face: Slot,
    id: u16,
}
pub(crate) fn bitmap(glyph: Glyph, size: i32) -> Rc<Bitmap> {
    MASKS.with(|storage| {
        let mut m = storage.borrow_mut();
        let key = (glyph.face, glyph.id, size);
        if let Some(b) = m.get(&key) {
            return b.clone();
        }
        if m.len() >= 1024 {
            m.clear();
        }
        let b = match glyph.face {
            Slot::Base => {
                let (metrics, mask) = rasterizer().rasterize_indexed(glyph.id, size as f32);
                Bitmap { metrics, mask }
            }
            Slot::Fixture => FIXTURE.with(|face| cjk::raster(face, glyph.id, size)),
            Slot::System => SYSTEM.with(|face| {
                face.as_ref()
                    .map_or_else(cjk::empty, |face| cjk::raster(face, glyph.id, size))
            }),
        };
        let b = Rc::new(b);
        m.insert(key, b.clone());
        b
    })
}
pub(crate) struct Placement {
    pub(crate) glyph: Glyph,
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
    let mut run = Run {
        glyphs: Vec::new(),
        width: 0,
        missing: 0,
    };
    if !s.chars().any(cjk::is_japanese_script) {
        BASE.with(|f| append(&mut run, s, size, Slot::Base, f));
        return run;
    }
    let mut start = 0;
    let mut face = None;
    for (offset, g) in s.grapheme_indices(true) {
        let slot = choose_face(g);
        if face.is_some_and(|p| p != slot) {
            append_span(&mut run, &s[start..offset], size, face.unwrap());
            start = offset;
        }
        face = Some(slot);
    }
    if let Some(face) = face {
        append_span(&mut run, &s[start..], size, face);
    }
    run
}
fn choose_face(text: &str) -> Slot {
    if !text.chars().any(cjk::is_japanese_script) {
        return Slot::Base;
    }
    let covers = |face: &rustybuzz::Face<'_>| {
        text.chars().all(|c| {
            matches!(c as u32,0xfe00..=0xfe0f|0xe0100..=0xe01ef) || face.glyph_index(c).is_some()
        })
    };
    if FIXTURE.with(covers) {
        return Slot::Fixture;
    }
    if SYSTEM.with(|font| font.as_ref().is_some_and(covers)) {
        return Slot::System;
    }
    Slot::Base
}
fn append_span(out: &mut Run, text: &str, size: i32, slot: Slot) {
    match slot {
        Slot::Base => BASE.with(|f| append(out, text, size, slot, f)),
        Slot::Fixture => FIXTURE.with(|f| append(out, text, size, slot, f)),
        Slot::System => SYSTEM.with(|f| {
            if let Some(f) = f {
                append(out, text, size, slot, f);
            }
        }),
    }
}
fn append(out: &mut Run, text: &str, size: i32, slot: Slot, face: &rustybuzz::Face<'_>) {
    let mut input = rustybuzz::UnicodeBuffer::new();
    input.push_str(text);
    input.guess_segment_properties();
    if slot != Slot::Base {
        if let Ok(lang) = "ja".parse() {
            input.set_language(lang);
        }
    }
    let shaped = rustybuzz::shape(face, &[], input);
    let scale = size as f32 / (face.units_per_em() as f32);
    let px = |u: i64| (u as f32 * scale).round() as i32;
    let mut at = 0i64;
    let x = out.width;
    for (glyph, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        let id = glyph.glyph_id as u16;
        let glyph = if id == 0 {
            out.missing += 1;
            Glyph {
                face: Slot::Base,
                id: rasterizer().lookup_glyph_index('□'),
            }
        } else {
            Glyph { face: slot, id }
        };
        out.glyphs.push(Placement {
            glyph,
            x: x + px(at + i64::from(pos.x_offset)),
            y: px(i64::from(pos.y_offset)),
        });
        at += i64::from(pos.x_advance);
    }
    out.width = x.saturating_add(px(at).max(0));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn some_unicode_runs_have_real_font_glyphs() {
        for s in [
            "café",
            "Кириллица",
            "Ελλάδα",
            "a\u{301}",
            "سلام",
            "日本語・片陰",
            "ひらがなカタカナ",
        ] {
            let r = shape(s, 24);
            assert!(r.width > 0);
            assert_eq!(r.missing, 0, "{s}");
            assert!(r
                .glyphs
                .iter()
                .any(|g| !bitmap(g.glyph, 24).mask.is_empty()));
        }
    }
    #[test]
    fn japanese_glyph_masks_differ_from_either_substitute_and_each_other() {
        let sequence = shape("日本語", 24);
        assert!(sequence
            .glyphs
            .iter()
            .all(|g| g.glyph.face == Slot::Fixture));
        let masks: Vec<_> = sequence
            .glyphs
            .iter()
            .map(|g| bitmap(g.glyph, 24))
            .collect();
        assert_eq!(masks.len(), 3);
        assert!(masks
            .iter()
            .all(|a| a.mask.iter().filter(|&&v| v > 60).count() > 70));
        assert_ne!(masks[0].mask, masks[1].mask);
        assert_ne!(masks[1].mask, masks[2].mask);
        assert_ne!(
            masks[0].mask,
            bitmap(shape("?", 24).glyphs[0].glyph, 24).mask
        );
    }
    #[test]
    fn optional_system_font_covers_a_character_outside_the_fixture() {
        if SYSTEM.with(|f| f.as_ref().is_some_and(|f| f.glyph_index('鬱').is_some())) {
            let r = shape("鬱", 24);
            assert_eq!(r.missing, 0);
            assert_eq!(r.glyphs[0].glyph.face, Slot::System);
            assert!(bitmap(r.glyphs[0].glyph, 24).mask.iter().any(|&v| v > 190));
        }
    }
}
