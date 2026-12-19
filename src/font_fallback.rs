//! Non-ASCII glyph fallback for the independent local CPU renderer.
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::OnceLock};
use unicode_segmentation::UnicodeSegmentation;

use crate::font::Typeface;
mod cjk;
const FIXTURE_JP: &[u8] = include_bytes!("../assets/katakage-local-japanese.otf");
fn rasterizer(family: Typeface) -> &'static fontdue::Font {
    static FONT: [OnceLock<fontdue::Font>; 6] = [const { OnceLock::new() }; 6];
    FONT[family.index()].get_or_init(|| {
        fontdue::Font::from_bytes(family.bytes(), fontdue::FontSettings::default())
            .expect("validated bundled font")
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Slot {
    Primary(Typeface),
    Fixture,
    System,
}
thread_local! {
    static PRIMARY:[rustybuzz::Face<'static>;6]=Typeface::ALL.map(|f|rustybuzz::Face::from_slice(f.bytes(),0).expect("validated bundled face"));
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
            Slot::Primary(family) => {
                let (metrics, mask) = rasterizer(family).rasterize_indexed(glyph.id, size as f32);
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
#[derive(Clone, Copy)]
pub(crate) struct Cluster {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) left: i32,
    pub(crate) right: i32,
    pub(crate) rtl: bool,
}
pub(crate) struct Run {
    pub(crate) glyphs: Vec<Placement>,
    pub(crate) width: i32,
    pub(crate) missing: usize,
    clusters: Vec<Cluster>,
}
pub(crate) fn contains_cjk(text: &str) -> bool {
    text.chars().any(cjk::is_japanese_script)
}
pub(crate) fn shape(s: &str, size: i32, family: Typeface) -> Run {
    shape_mode(s, size, family, false)
}
pub(crate) fn clusters(s: &str, size: i32, family: Typeface) -> Vec<Cluster> {
    shape_mode(s, size, family, true).clusters
}
fn shape_mode(s: &str, size: i32, family: Typeface, capture: bool) -> Run {
    let mut run = Run {
        glyphs: Vec::new(),
        width: 0,
        missing: 0,
        clusters: vec![],
    };
    if s.is_ascii() || (family == Typeface::DEFAULT && !s.chars().any(cjk::is_japanese_script)) {
        append_span(&mut run, s, 0, size, Slot::Primary(family), capture);
        return run;
    }
    let mut start = 0;
    let mut face = None;
    for (offset, g) in s.grapheme_indices(true) {
        let slot = choose_face(g, family);
        if let Some(old) = face.filter(|p| *p != slot) {
            append_span(&mut run, &s[start..offset], start, size, old, capture);
            start = offset;
        }
        face = Some(slot);
    }
    if let Some(face) = face {
        append_span(&mut run, &s[start..], start, size, face, capture);
    }
    run
}
fn choose_face(text: &str, family: Typeface) -> Slot {
    let covers = |face: &rustybuzz::Face<'_>| {
        text.chars().all(|c| {
            matches!(c as u32,0xfe00..=0xfe0f|0xe0100..=0xe01ef) || face.glyph_index(c).is_some()
        })
    };
    if text.chars().any(cjk::is_japanese_script) {
        if FIXTURE.with(covers) {
            return Slot::Fixture;
        }
        if SYSTEM.with(|font| font.as_ref().is_some_and(covers)) {
            return Slot::System;
        }
    } else if family == Typeface::DEFAULT || PRIMARY.with(|f| covers(&f[family.index()])) {
        return Slot::Primary(family);
    }
    Slot::Primary(Typeface::DEFAULT)
}
fn append_span(out: &mut Run, text: &str, offset: usize, size: i32, slot: Slot, capture: bool) {
    match slot {
        Slot::Primary(family) => {
            PRIMARY.with(|f| append(out, text, offset, size, slot, capture, &f[family.index()]))
        }
        Slot::Fixture => FIXTURE.with(|f| append(out, text, offset, size, slot, capture, f)),
        Slot::System => SYSTEM.with(|f| {
            if let Some(f) = f {
                append(out, text, offset, size, slot, capture, f)
            }
        }),
    }
}
fn append(
    out: &mut Run,
    text: &str,
    offset: usize,
    size: i32,
    slot: Slot,
    capture: bool,
    face: &rustybuzz::Face<'_>,
) {
    let mut input = rustybuzz::UnicodeBuffer::new();
    input.push_str(text);
    input.guess_segment_properties();
    if matches!(slot, Slot::Fixture | Slot::System) {
        if let Ok(lang) = "ja".parse() {
            input.set_language(lang);
        }
    }
    let rtl = input.direction() == rustybuzz::Direction::RightToLeft;
    let shaped = rustybuzz::shape(face, &[], input);
    let mut ends = Vec::new();
    if capture {
        ends.extend(shaped.glyph_infos().iter().map(|g| g.cluster as usize));
        ends.push(text.len());
        ends.sort_unstable();
        ends.dedup();
    }
    let scale = size as f32 / (face.units_per_em() as f32);
    let px = |u: i64| (u as f32 * scale).round() as i32;
    let mut at = 0i64;
    let x = out.width;
    let first_cluster = out.clusters.len();
    for (glyph, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        if capture {
            let from = glyph.cluster as usize;
            if let Some(&next) = ends.get(ends.partition_point(|&z| z <= from)) {
                if text.is_char_boundary(from) && text.is_char_boundary(next) {
                    let p = x + px(at);
                    let q = x + px(at + i64::from(pos.x_advance));
                    let start = offset + from;
                    if let Some(z) = out
                        .clusters
                        .get_mut(first_cluster..)
                        .and_then(|v| v.last_mut())
                        .filter(|z| z.start == start)
                    {
                        z.left = z.left.min(p.min(q));
                        z.right = z.right.max(p.max(q));
                    } else {
                        out.clusters.push(Cluster {
                            start,
                            end: offset + next,
                            left: p.min(q),
                            right: p.max(q),
                            rtl,
                        });
                    }
                }
            }
        }
        let id = glyph.glyph_id as u16;
        let glyph = if id == 0 {
            out.missing += 1;
            Glyph {
                face: Slot::Primary(Typeface::DEFAULT),
                id: rasterizer(Typeface::DEFAULT).lookup_glyph_index('□'),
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
            let r = shape(s, 24, Typeface::DEFAULT);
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
        let sequence = shape("日本語", 24, Typeface::DEFAULT);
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
            bitmap(shape("?", 24, Typeface::DEFAULT).glyphs[0].glyph, 24).mask
        );
    }
    #[test]
    fn optional_system_font_covers_a_character_outside_the_fixture() {
        if SYSTEM.with(|f| f.as_ref().is_some_and(|f| f.glyph_index('鬱').is_some())) {
            let r = shape("鬱", 24, Typeface::DEFAULT);
            assert_eq!(r.missing, 0);
            assert_eq!(r.glyphs[0].glyph.face, Slot::System);
            assert!(bitmap(r.glyphs[0].glyph, 24).mask.iter().any(|&v| v > 190));
        }
    }
}
