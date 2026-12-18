//! Pointer mapping and logical document-order selection for laid-out text.
//! Non-ASCII shaped runs currently snap as one cluster group.
use crate::{
    font, font_fallback,
    layout::{Op, Rect, Scene},
};
use std::sync::atomic::{AtomicU64, Ordering};
use unicode_bidi::{bidi_class, BidiClass};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Join {
    Tight,
    Space,
    Line,
}
pub(crate) struct Fragment {
    pub op: usize,
    pub paragraph: usize,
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
fn is_rtl(text: &str) -> bool {
    text.chars()
        .find_map(|c| match bidi_class(c) {
            BidiClass::R | BidiClass::AL => Some(true),
            BidiClass::L => Some(false),
            _ => None,
        })
        .unwrap_or(false)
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
    let offset = if font_fallback::requires_shape(text) {
        if (dx >= r.w / 2) != is_rtl(text) {
            text.len()
        } else {
            0
        }
    } else {
        let mut x = 0;
        let mut result = text.len();
        for (off, c) in text.char_indices() {
            let advance = font::advance(c, style.font);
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
            let clipped = if font_fallback::requires_shape(text) {
                *r
            } else {
                Rect {
                    x: r.x + font::measure(&text[..from], style.font),
                    w: font::measure(&text[from..to], style.font),
                    ..*r
                }
            };
            if clipped.w > 0 && clipped.h > 0 {
                result.bounds.push(clipped);
            }
        }
        paragraph = Some(f.paragraph);
    }
    (!result.text.is_empty()).then_some(result)
}
