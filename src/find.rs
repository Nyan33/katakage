//! Case-insensitive find over laid-out, visible document text only.
use crate::{
    font,
    layout::{Op, Rect, Scene},
    text_selection::Join,
};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    pub bounds: Vec<Rect>,
}
#[derive(Debug)]
struct Run {
    start: usize,
    end: usize,
    op: usize,
}
#[derive(Debug)]
pub(crate) struct Index {
    text: String,
    runs: Vec<Run>,
}
impl Index {
    fn new(scene: &Scene) -> Self {
        let mut index = Self {
            text: String::new(),
            runs: vec![],
        };
        let mut paragraph = None;
        for f in &scene.text_fragments {
            let Op::Text { text, .. } = &scene.ops[f.op] else {
                continue;
            };
            if !index.text.is_empty()
                && !index.text.ends_with(' ')
                && (paragraph != Some(f.paragraph) || f.join != Join::Tight)
            {
                index.text.push(' ');
            }
            paragraph = Some(f.paragraph);
            let start = index.text.len();
            for c in text.chars() {
                if c.is_whitespace() {
                    if !index.text.ends_with(' ') {
                        index.text.push(' ');
                    }
                } else {
                    index.text.extend(c.to_lowercase());
                }
            }
            if index.text.len() > 2_000_000 {
                index.text.truncate(start);
                break;
            }
            if start < index.text.len() {
                index.runs.push(Run {
                    start,
                    end: index.text.len(),
                    op: f.op,
                });
            }
        }
        index
    }
}
pub(crate) fn matches(scene: &Scene, query: &str, limit: usize) -> Vec<Match> {
    if query.len() > 4096 || limit == 0 {
        return vec![];
    }
    let needle = query
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ");
    if needle.is_empty() || needle.len() > 1024 {
        return vec![];
    }
    let idx = scene.search_index.get_or_init(|| Index::new(scene));
    let mut next = 0;
    idx.text
        .match_indices(&needle)
        .take(limit.min(256))
        .filter_map(|(start, part)| {
            let end = start + part.len();
            while next < idx.runs.len() && idx.runs[next].end <= start {
                next += 1;
            }
            let bounds = idx.runs[next..]
                .iter()
                .take_while(|r| r.start < end)
                .filter_map(|r| {
                    let Op::Text {
                        text, rect, style, ..
                    } = &scene.ops[r.op]
                    else {
                        return None;
                    };
                    // Use exact ASCII advance; a shaped run stays together to preserve
                    // ligatures and right-to-left shaping.
                    let bound = if text.is_ascii() && !text.contains(char::is_whitespace) {
                        let a = start.saturating_sub(r.start).min(text.len());
                        let b = end.saturating_sub(r.start).min(text.len());
                        Rect {
                            x: rect.x + font::measure(&text[..a], style.font),
                            w: font::measure(&text[a..b], style.font),
                            ..*rect
                        }
                    } else {
                        *rect
                    };
                    (bound.w > 0 && bound.h > 0).then_some(bound)
                })
                .collect::<Vec<_>>();
            (!bounds.is_empty()).then_some(Match { bounds })
        })
        .collect()
}
