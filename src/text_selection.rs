//! Pointer mapping and logical document-order selection for laid-out text.
//! Shaped glyph clusters stay indivisible, including combining marks and ligatures.
use crate::{
    css::Style,
    font_fallback,
    layout::{Op, Rect, Scene},
};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Join {
    Tight,
    Space,
    Line,
}
pub(crate) struct Fragment {
    pub op: usize,
    pub paragraph: usize,
    pub owner: usize,
    pub join: Join,
}
impl std::fmt::Debug for Fragment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextFragment")
            .field("op", &self.op)
            .finish()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextPoint {
    epoch: u64,
    fragment: usize,
    offset: usize,
}
impl TextPoint {
    pub(crate) fn in_scene(sc: &Scene, fragment: usize, offset: usize) -> Self {
        Self {
            epoch: sc.text_epoch,
            fragment,
            offset,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSelection {
    pub text: String,
    pub bounds: Vec<Rect>,
}
pub(crate) fn epoch() -> u64 {
    static EPOCH: AtomicU64 = AtomicU64::new(1);
    EPOCH.fetch_add(1, Ordering::Relaxed)
}
fn dist(v: i32, a: i32, size: i32) -> i64 {
    let v = i64::from(v);
    let a = i64::from(a);
    (a - v).max(v - (a + i64::from(size))).max(0)
}
fn shaped_offset(text: &str, style: &Style, x: i32) -> usize {
    let clusters = font_fallback::clusters(text, style.font, style.typeface());
    clusters
        .iter()
        .flat_map(|c| {
            [
                (c.left, if c.rtl { c.end } else { c.start }),
                (c.right, if c.rtl { c.start } else { c.end }),
            ]
        })
        .min_by_key(|&(at, _)| i64::from(x).abs_diff(i64::from(at)))
        .map_or(0, |p| p.1)
}
pub(crate) fn run_rects(r: Rect, text: &str, style: &Style, from: usize, to: usize) -> Vec<Rect> {
    if from >= to || !text.is_char_boundary(from) || !text.is_char_boundary(to) {
        return vec![];
    }
    if from == 0 && to == text.len() {
        return if r.w > 0 && r.h > 0 { vec![r] } else { vec![] };
    }
    if !style.typeface().shaped(text) {
        return vec![Rect {
            x: r.x + style.typeface().measure(&text[..from], style.font),
            w: style.typeface().measure(&text[from..to], style.font),
            ..r
        }];
    }
    let mut spans: Vec<_> = font_fallback::clusters(text, style.font, style.typeface())
        .into_iter()
        .filter(|c| c.start < to && c.end > from && c.right > c.left)
        .map(|c| (c.left, c.right))
        .collect();
    spans.sort_unstable();
    let mut rects: Vec<Rect> = Vec::new();
    for (left, right) in spans {
        let (left, right) = (left.clamp(0, r.w), right.clamp(0, r.w));
        if right <= left {
            continue;
        }
        let x = r.x + left;
        if let Some(prev) = rects.last_mut().filter(|z| z.x + z.w >= x) {
            prev.w = prev.w.max(r.x + right - prev.x);
        } else {
            rects.push(Rect {
                x,
                w: right - left,
                ..r
            });
        }
    }
    rects
}
pub(crate) fn point(sc: &Scene, x: i32, y: i32) -> Option<TextPoint> {
    let (index, fragment) = sc.text_fragments.iter().enumerate().min_by_key(|(_, f)| {
        let Op::Text { rect: r, .. } = &sc.ops[f.op] else {
            unreachable!("text fragment must refer to a text operation")
        };
        (dist(y, r.y, r.h), dist(x, r.x, r.w))
    })?;
    let Op::Text {
        rect: r,
        text,
        style,
        ..
    } = &sc.ops[fragment.op]
    else {
        return None;
    };
    let dx = x.saturating_sub(r.x).clamp(0, r.w.max(0));
    let offset = if style.typeface().shaped(text) {
        shaped_offset(text, style, dx)
    } else {
        let mut x = 0;
        let mut result = text.len();
        for (off, c) in text.char_indices() {
            let advance = style.typeface().advance(c, style.font);
            if dx < x + (advance + 1) / 2 {
                result = off;
                break;
            }
            x += advance;
        }
        result
    };
    Some(TextPoint {
        epoch: sc.text_epoch,
        fragment: index,
        offset,
    })
}
pub(crate) fn all(sc: &Scene) -> Option<TextSelection> {
    let last = sc.text_fragments.len().checked_sub(1)?;
    let Op::Text { text, .. } = &sc.ops[sc.text_fragments[last].op] else {
        return None;
    };
    let point = |fragment, offset| TextPoint {
        epoch: sc.text_epoch,
        fragment,
        offset,
    };
    select(sc, point(0, 0), point(last, text.len()))
}
pub(crate) fn select(sc: &Scene, a: TextPoint, b: TextPoint) -> Option<TextSelection> {
    if a.epoch != sc.text_epoch || b.epoch != sc.text_epoch || a == b {
        return None;
    }
    let ((lo, first), (hi, last)) = {
        let a = (a.fragment, a.offset);
        let b = (b.fragment, b.offset);
        if a < b {
            (a, b)
        } else {
            (b, a)
        }
    };
    let mut result = TextSelection {
        text: String::new(),
        bounds: vec![],
    };
    let mut paragraph = None;
    for i in lo..=hi {
        let f = &sc.text_fragments[i];
        let Op::Text {
            rect: r,
            text,
            style,
            ..
        } = &sc.ops[f.op]
        else {
            return None;
        };
        let from = if i == lo { first } else { 0 };
        let to = if i == hi { last } else { text.len() };
        if i > lo {
            let join = if paragraph == Some(f.paragraph) {
                f.join
            } else {
                Join::Line
            };
            if join == Join::Line {
                result.text.push('\n');
            } else if join == Join::Space && !result.text.ends_with(char::is_whitespace) {
                result.text.push(' ');
            }
        }
        if from < to {
            result.text.push_str(text.get(from..to)?);
            result.bounds.extend(run_rects(*r, text, style, from, to));
        }
        paragraph = Some(f.paragraph);
    }
    (!result.text.is_empty()).then_some(result)
}
