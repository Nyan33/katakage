//! Roles and names derived from the same local document that was laid out.
//! This is an engine projection, not an OS screen-reader adapter.
use crate::{
    controls,
    dom::{Document, Id, Node},
    layout::{Op, Rect, Scene},
    text_selection::Join,
};
use std::collections::{BTreeMap, HashMap};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    pub id: Id,
    pub level: u8,
    pub name: String,
    pub bounds: Rect,
    pub fragment: Option<String>,
}
#[derive(Clone, Copy, Default)]
struct Ancestry {
    hidden: bool,
    heading: Option<Id>,
    link: Option<Id>,
    label: Option<Id>,
}
#[derive(Default)]
struct Label {
    value: String,
    bounds: Option<Rect>,
    image_before: bool,
}
impl Label {
    fn push(&mut self, text: &str, separator: bool, rect: Rect, image: bool) {
        if text.is_empty() {
            return;
        }
        self.bounds = Some(self.bounds.map_or(rect, |a| {
            let x = a.x.min(rect.x);
            let y = a.y.min(rect.y);
            Rect {
                x,
                y,
                w: (a.x + a.w).max(rect.x + rect.w) - x,
                h: (a.y + a.h).max(rect.y + rect.h) - y,
            }
        }));
        if self.value.len() < 1024 {
            if (separator || self.image_before || image)
                && !self.value.is_empty()
                && !self.value.ends_with(char::is_whitespace)
            {
                self.value.push(' ');
            }
            self.value.extend(text.chars().take(256));
            self.image_before = image;
        }
    }
}
fn heading_level(n: &Node) -> Option<u8> {
    let role = n
        .attr("role")
        .and_then(|r| r.split_ascii_whitespace().next());
    if matches!(role, Some("none" | "presentation")) {
        return None;
    }
    match (n.tag(), role) {
        ("h1", _) => Some(1),
        ("h2", _) => Some(2),
        ("h3", _) => Some(3),
        ("h4", _) => Some(4),
        ("h5", _) => Some(5),
        ("h6", _) => Some(6),
        (_, Some("heading")) => Some(
            n.attr("aria-level")
                .and_then(|v| v.parse::<u8>().ok())
                .filter(|v| *v > 0)
                .unwrap_or(2),
        ),
        _ => None,
    }
}
fn plain(t: &str) -> String {
    let t = t
        .chars()
        .take(1024)
        .filter(|c| !c.is_control() || c.is_whitespace())
        .collect::<String>();
    t.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(256)
        .collect()
}
pub(crate) fn build(doc: &Document, choices: &controls::Book, sc: &mut Scene) {
    let mut ancestry = Vec::<Ancestry>::with_capacity(doc.nodes.len());
    for (id, n) in doc.nodes.iter().enumerate() {
        let mut a = n
            .parent
            .and_then(|p| ancestry.get(p))
            .copied()
            .unwrap_or_default();
        if n.attr("aria-hidden")
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"))
        {
            a.hidden = true;
        }
        if !a.hidden && heading_level(n).is_some() {
            a.heading = Some(id);
        }
        if !a.hidden && n.tag() == "a" && n.attr("href").is_some() {
            a.link = Some(id);
        }
        a.label = choices.labels.get(&id).copied().or(a.label);
        ancestry.push(a)
    }
    let mut headings = BTreeMap::<Id, Label>::new();
    let mut links = HashMap::<Id, Label>::new();
    let mut choice_labels = HashMap::<Id, Label>::new();
    let mut text = sc.text_fragments.iter().peekable();
    let mut image = sc.image_fragments.iter().peekable();
    while text.peek().is_some() || image.peek().is_some() {
        let take_img = image
            .peek()
            .is_some_and(|im| text.peek().map_or(true, |text| im.0 < text.op));
        let (id, rect, word, separator) = if take_img {
            let &(_, id, rect) = image.next().unwrap();
            let Some(alt) = doc.nodes[id].attr("alt").filter(|s| !s.trim().is_empty()) else {
                continue;
            };
            (id, rect, alt, true)
        } else {
            let f = text.next().unwrap();
            let Op::Text { text, rect, .. } = &sc.ops[f.op] else {
                continue;
            };
            (f.owner, *rect, text.as_str(), f.join != Join::Tight)
        };
        let a = ancestry[id];
        if let Some(c) = a.label {
            if !a.hidden {
                choice_labels
                    .entry(c)
                    .or_default()
                    .push(word, separator, rect, take_img);
            }
            sc.choice_aliases.push((rect, c));
        }
        if a.hidden {
            continue;
        }
        if let Some(h) = a.heading {
            headings
                .entry(h)
                .or_default()
                .push(word, separator, rect, take_img);
        }
        if let Some(l) = a.link {
            links
                .entry(l)
                .or_default()
                .push(word, separator, rect, take_img);
        }
    }
    sc.headings = headings
        .into_iter()
        .filter_map(|(id, label)| {
            let n = &doc.nodes[id];
            let name = plain(
                n.attr("aria-label")
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&label.value),
            );
            (!name.is_empty()).then_some(Heading {
                id,
                level: heading_level(n)?,
                name,
                bounds: label.bounds?,
                fragment: n
                    .attr("id")
                    .filter(|frag| sc.anchor(frag).is_some())
                    .map(str::to_owned),
            })
        })
        .collect();
    for c in &mut sc.choices {
        if ancestry[c.key.node].hidden {
            continue;
        }
        let n = &doc.nodes[c.key.node];
        let fallback = choice_labels
            .get(&c.key.node)
            .map(|l| l.value.as_str())
            .unwrap_or("");
        let name = plain(
            n.attr("aria-label")
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(fallback),
        );
        c.label = (!name.is_empty()).then_some(name);
    }
    let names = sc
        .keyboard_links()
        .iter()
        .filter_map(|t| {
            if ancestry[t.id].hidden {
                return None;
            }
            let n = &doc.nodes[t.id];
            let label = links.get(&t.id).map(|p| p.value.as_str()).unwrap_or("");
            let name = plain(
                n.attr("aria-label")
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(label),
            );
            (!name.is_empty()).then_some((t.id, name))
        })
        .collect::<Vec<_>>();
    for (id, name) in names {
        sc.set_link_name(id, name);
    }
}
