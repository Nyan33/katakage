//! Word selection starts inside an actual painted text run, not the nearest
//! caret in empty space. Map Unicode word boundaries back to original bytes.
use crate::{
    font_fallback,
    layout::{Op, Scene},
    text_selection::{self, Join},
    TextPoint, TextSelection,
};
use unicode_segmentation::UnicodeSegmentation;

pub(crate) fn at(sc: &Scene, x: i32, y: i32) -> Option<TextSelection> {
    let (hit, inner) = sc
        .text_fragments
        .iter()
        .enumerate()
        .rev()
        .find_map(|(i, f)| {
            let Op::Text {
                rect: r,
                text,
                style,
                ..
            } = &sc.ops[f.op]
            else {
                return None;
            };
            if !r.contains(x, y) {
                return None;
            }
            let dx = x - r.x;
            let off = if style.typeface().shaped(text) {
                font_fallback::clusters(text, style.font, style.typeface())
                    .iter()
                    .find(|c| dx >= c.left && dx < c.right)
                    .map(|c| c.start)
            } else {
                let mut px = 0;
                text.char_indices().find_map(|(off, ch)| {
                    let left = px;
                    px += style.typeface().advance(ch, style.font);
                    (left <= dx && dx < px).then_some(off)
                })
            }?;
            Some((i, off))
        })?;
    let fields = &sc.text_fragments;
    let paragraph = fields[hit].paragraph;
    const MAX_FRAG: usize = 512;
    const MAX_BYTES: usize = 128 * 1024;
    let mut lo = hit;
    while lo > 0 && fields[lo].join == Join::Tight && fields[lo - 1].paragraph == paragraph {
        if hit - lo >= MAX_FRAG {
            return None;
        }
        lo -= 1;
    }
    let mut hi = hit;
    while hi + 1 < fields.len()
        && fields[hi + 1].join == Join::Tight
        && fields[hi + 1].paragraph == paragraph
    {
        if hi - lo + 1 >= MAX_FRAG {
            return None;
        }
        hi += 1;
    }
    let mut joined = String::new();
    let mut spans = Vec::with_capacity(hi - lo + 1);
    let mut pos = None;
    for (i, f) in fields.iter().enumerate().take(hi + 1).skip(lo) {
        let Op::Text { text, .. } = &sc.ops[f.op] else {
            return None;
        };
        if text.len() > MAX_BYTES.saturating_sub(joined.len()) {
            return None;
        }
        let start = joined.len();
        if hit == i {
            pos = Some(start + inner);
        }
        joined.push_str(text);
        spans.push((i, start, joined.len()));
    }
    let pos = pos?;
    let (start, part) = joined
        .split_word_bound_indices()
        .find(|(i, s)| *i <= pos && pos < *i + s.len())?;
    if part.trim().is_empty() {
        return None;
    }
    let end = start + part.len();
    let &(a, sa, _) = spans.iter().find(|(_, s, e)| *s <= start && start < *e)?;
    let &(b, sb, _) = spans.iter().find(|(_, s, e)| *s < end && end <= *e)?;
    let p = |fragment, offset| TextPoint::in_scene(sc, fragment, offset);
    text_selection::select(sc, p(a, start - sa), p(b, end - sb))
}
