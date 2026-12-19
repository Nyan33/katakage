//! Case-insensitive find over laid-out, visible document text only.
use icu_normalizer::ComposingNormalizerBorrowed;
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    layout::{Op, Rect, Scene},
    text_selection::{self, Join},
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
    // Only nontrivial runs need a map; the two ends are UTF-8 bytes in the
    // normalized searchable run and in the original displayed grapheme.
    offsets: Vec<(u32, u32)>,
}

/// Canonical matching never changes what is rendered, copied, or opened.
/// ASCII words use a direct byte map and allocate no per-character metadata.
fn folded(s: &str, previous_space: bool, map: bool) -> (String, Vec<(u32, u32)>) {
    if s.is_ascii() && !s.bytes().any(|b| b.is_ascii_whitespace()) {
        return (s.to_ascii_lowercase(), Vec::new());
    }
    let nfc = ComposingNormalizerBorrowed::new_nfc();
    let mut out = String::with_capacity(s.len());
    let mut offsets = Vec::new();
    let mut identity = true;
    let mut space = previous_space;
    for (i, glyph) in s.grapheme_indices(true) {
        let prev = out.len();
        if glyph.chars().all(char::is_whitespace) {
            if !space {
                out.push(' ');
            }
            space = true;
        } else if glyph.is_ascii() {
            space = false;
            out.extend(glyph.bytes().map(|b| char::from(b.to_ascii_lowercase())));
        } else {
            space = false;
            let lower = glyph
                .chars()
                .flat_map(char::to_lowercase)
                .collect::<String>();
            out.push_str(nfc.normalize(&lower).as_ref());
        }
        // Even when byte lengths happen to match, changed UTF-8 boundaries or
        // reordered marks cannot be used as source byte offsets.
        identity &= prev == i && out.get(prev..) == Some(glyph);
        if map {
            offsets.push((out.len() as u32, (i + glyph.len()) as u32));
        }
    }
    (out, if identity { Vec::new() } else { offsets })
}

fn original_range(offsets: &[(u32, u32)], start: usize, end: usize) -> (usize, usize) {
    if offsets.is_empty() {
        return (start, end);
    }
    let before = offsets.partition_point(|&(n, _)| n as usize <= start);
    let last = offsets.partition_point(|&(n, _)| (n as usize) < end);
    let a = before.checked_sub(1).map_or(0, |i| offsets[i].1 as usize);
    let b = offsets
        .get(last)
        .or_else(|| offsets.last())
        .map_or(a, |x| x.1 as usize);
    (a, b)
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
            let (word, offsets) = folded(text, index.text.ends_with(' '), true);
            index.text.push_str(&word);
            if index.text.len() > 2_000_000 {
                index.text.truncate(start);
                break;
            }
            if start < index.text.len() {
                index.runs.push(Run {
                    start,
                    end: index.text.len(),
                    op: f.op,
                    offsets,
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
    let (folded_query, _) = folded(query, false, false);
    let needle = folded_query.trim();
    if needle.is_empty() || needle.len() > 1024 {
        return vec![];
    }
    let idx = scene.search_index.get_or_init(|| Index::new(scene));
    let mut next = 0;
    idx.text
        .match_indices(needle)
        .take(limit.min(256))
        .filter_map(|(start, part)| {
            let end = start + part.len();
            while next < idx.runs.len() && idx.runs[next].end <= start {
                next += 1;
            }
            let bounds = idx.runs[next..]
                .iter()
                .take_while(|r| r.start < end)
                .flat_map(|r| {
                    let Op::Text {
                        text, rect, style, ..
                    } = &scene.ops[r.op]
                    else {
                        return vec![];
                    };
                    let a = start.saturating_sub(r.start);
                    let b = end.min(r.end).saturating_sub(r.start);
                    let (a, b) = original_range(&r.offsets, a, b);
                    text_selection::run_rects(*rect, text, style, a, b)
                })
                .filter(|r| r.w > 0 && r.h > 0)
                .collect::<Vec<_>>();
            (!bounds.is_empty()).then_some(Match { bounds })
        })
        .collect()
}
