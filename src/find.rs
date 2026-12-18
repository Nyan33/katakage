//! Case-insensitive find over laid-out, visible document text only.
use crate::{
    font,
    layout::{Op, Rect, Scene},
};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub bounds: Vec<Rect>,
}
struct Run<'a> {
    start: usize,
    end: usize,
    text: &'a str,
    rect: Rect,
    baseline: i32,
    font: i32,
}

pub(crate) fn matches(scene: &Scene, query: &str, limit: usize) -> Vec<Match> {
    let needle = query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ");
    if needle.is_empty() || needle.len() > 1024 || limit == 0 {
        return vec![];
    }
    let mut buffer = String::new();
    let mut runs: Vec<Run<'_>> = vec![];
    for op in &scene.ops {
        let Op::Text {
            text,
            rect,
            baseline,
            style,
        } = op
        else {
            continue;
        };
        if let Some(prev) = runs.last() {
            let separates = prev.baseline != *baseline
                || prev.rect.x + prev.rect.w < rect.x
                || rect.x + rect.w < prev.rect.x;
            if separates && !buffer.ends_with(' ') {
                buffer.push(' ');
            }
        }
        let start = buffer.len();
        for c in text.chars() {
            if c.is_whitespace() {
                if !buffer.ends_with(' ') {
                    buffer.push(' ')
                }
            } else {
                buffer.extend(c.to_lowercase());
            }
        }
        if buffer.len() > 2_000_000 {
            break;
        }
        if start < buffer.len() {
            runs.push(Run {
                start,
                end: buffer.len(),
                text,
                rect: *rect,
                baseline: *baseline,
                font: style.font,
            });
        }
    }
    let mut next = 0;
    buffer
        .match_indices(&needle)
        .take(limit.min(256))
        .filter_map(|(start, part)| {
            let end = start + part.len();
            while next < runs.len() && runs[next].end <= start {
                next += 1;
            }
            let bounds = runs[next..]
                .iter()
                .take_while(|r| r.start < end)
                .map(|r| {
                    // For an ASCII word, exact advance gives precise substring geometry.
                    // Keep a shaped run together: splitting its ligatures is misleading.
                    if r.text.is_ascii() && !r.text.contains([' ', '\t']) {
                        let a = start.saturating_sub(r.start).min(r.text.len());
                        let b = end.saturating_sub(r.start).min(r.text.len());
                        let dx = font::measure(&r.text[..a], r.font);
                        let width = font::measure(&r.text[a..b], r.font);
                        Rect {
                            x: r.rect.x + dx,
                            w: width.max(1),
                            ..r.rect
                        }
                    } else {
                        r.rect
                    }
                })
                .filter(|r| r.w > 0 && r.h > 0)
                .collect::<Vec<_>>();
            (!bounds.is_empty()).then_some(Match { bounds })
        })
        .collect()
}
