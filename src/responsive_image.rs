//! Bounded candidate choice. This module never opens a file: the one chosen
//! relative URL is passed through the existing per-document scoped loader.
use crate::{
    css_rules::media_matches,
    dom::{Document, Id, Node},
};
#[derive(Clone, Copy)]
pub(crate) struct Candidate<'a> {
    pub path: &'a str,
    pub density: f32,
}
fn positive(v: &str) -> Option<f32> {
    v.parse::<f32>()
        .ok()
        .filter(|n| n.is_finite() && *n > 0. && *n <= 65536.)
}
fn slot(raw: Option<&str>, w: i32, h: Option<i32>) -> f32 {
    let width = w.max(1) as f32;
    for part in raw
        .filter(|v| v.len() <= 4096)
        .unwrap_or("")
        .split(',')
        .take(32)
    {
        let s = part.trim();
        let (query, len) = s
            .rsplit_once(char::is_whitespace)
            .map_or(("", s), |(m, l)| (m.trim(), l));
        if !query.is_empty() && !media_matches(query, w, h) {
            continue;
        }
        let n = len.strip_suffix("px").and_then(positive).or_else(|| {
            len.strip_suffix("vw")
                .and_then(positive)
                .map(|p| p * width / 100.)
        });
        if let Some(n) = n {
            return n.clamp(1., 65536.);
        }
    }
    width
}
fn candidates<'a>(
    n: &'a Node,
    fallback: Option<&'a str>,
    w: i32,
    h: Option<i32>,
    d: f32,
) -> Option<Candidate<'a>> {
    let raw = n.attr("srcset")?.trim();
    if raw.is_empty() || raw.len() > 8192 {
        return None;
    }
    let mut values = Vec::new();
    let mut mode = None;
    let slot = slot(n.attr("sizes"), w, h);
    for (i, c) in raw.split(',').enumerate() {
        if i >= 32 {
            return None;
        }
        let mut fields = c.split_ascii_whitespace();
        let path = fields.next()?;
        let tag = fields.next();
        if fields.next().is_some() {
            return None;
        }
        let (width, den) = match tag {
            None => (false, 1.),
            Some(v) if v.ends_with('x') => (false, positive(&v[..v.len() - 1])?),
            Some(v) if v.ends_with('w') => {
                let x = &v[..v.len() - 1];
                if !x.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let n = x.parse::<u32>().ok().filter(|n| *n > 0 && *n <= 65536)?;
                (true, n as f32 / slot)
            }
            _ => return None,
        };
        if mode.is_some_and(|m| m != width) {
            return None;
        }
        mode = Some(width);
        if !values.iter().any(|c: &Candidate| c.density == den) {
            values.push(Candidate { path, density: den });
        }
    }
    if mode == Some(false) && !values.iter().any(|c| c.density == 1.) {
        if let Some(path) = fallback.filter(|v| !v.is_empty()) {
            values.push(Candidate { path, density: 1. })
        }
    }
    values.sort_by(|a, b| a.density.total_cmp(&b.density));
    values
        .iter()
        .copied()
        .find(|c| c.density >= d)
        .or_else(|| values.last().copied())
}
pub(crate) fn for_image(
    doc: &Document,
    id: Id,
    w: i32,
    h: Option<i32>,
    d: f32,
    web: bool,
) -> Candidate<'_> {
    let img = &doc.nodes[id];
    let d = if d.is_finite() { d.clamp(0.5, 8.) } else { 1. };
    if let Some(p) = img
        .parent
        .map(|i| &doc.nodes[i])
        .filter(|a| a.tag() == "picture")
    {
        for &peer in &p.children {
            if peer == id {
                break;
            }
            let source = &doc.nodes[peer];
            if source.tag() != "source" {
                continue;
            }
            if source.attr("type").map(str::trim).is_some_and(|t| {
                !t.is_empty()
                    && !(web && t.eq_ignore_ascii_case("image/webp"))
                    && ![
                        "image/png",
                        "image/jpeg",
                        "image/svg+xml",
                        "image/x-portable-pixmap",
                    ]
                    .iter()
                    .any(|x| t.eq_ignore_ascii_case(x))
            }) {
                continue;
            }
            if source
                .attr("media")
                .map(str::trim)
                .is_some_and(|m| !m.is_empty() && !media_matches(m, w, h))
            {
                continue;
            }
            if let Some(c) = candidates(source, None, w, h, d) {
                return c;
            }
        }
    }
    let src = img.attr("src").unwrap_or("");
    candidates(img, Some(src), w, h, d).unwrap_or(Candidate {
        path: src,
        density: 1.,
    })
}
