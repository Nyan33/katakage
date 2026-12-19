//! Roles and names derived from the same local document that was laid out.
//! This is an engine projection, not an OS screen-reader adapter.
use crate::{
    controls,
    dom::{Document, Id, Kind, Node},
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
/// Bounded, same-document IDREF naming for the roles this engine projects.
/// References are not recursive: an indirectly referenced aria-labelledby
/// attribute cannot repeat or cycle. This is not the complete AccName API.
struct Names<'a> {
    doc: &'a Document,
    ids: HashMap<&'a str, Id>,
    resolved: HashMap<Id, String>,
}
impl<'a> Names<'a> {
    fn new(doc: &'a Document) -> Self {
        let mut ids = HashMap::new();
        if doc
            .nodes
            .iter()
            .any(|n| n.attr("aria-labelledby").is_some())
        {
            for (id, node) in doc.nodes.iter().enumerate() {
                if let Some(key) = node.attr("id").filter(|s| !s.is_empty()) {
                    ids.entry(key).or_insert(id);
                }
            }
        }
        Self {
            doc,
            ids,
            resolved: HashMap::new(),
        }
    }

    fn name(&mut self, node: &Node, contents: &str) -> String {
        if let Some(refs) = node.attr("aria-labelledby") {
            let mut used = Vec::new();
            let mut label = String::new();
            for key in refs.split_ascii_whitespace().take(16) {
                let Some(&id) = self.ids.get(key) else {
                    continue;
                };
                if used.contains(&id) {
                    continue;
                }
                used.push(id);
                if self.resolved.len() >= 512 {
                    self.resolved.clear();
                }
                let alternative = self
                    .resolved
                    .entry(id)
                    .or_insert_with(|| referenced_text(self.doc, id));
                if !alternative.is_empty() {
                    separator(&mut label);
                    label.push_str(alternative);
                }
                if label.len() >= 1024 {
                    break;
                }
            }
            if !label.is_empty() {
                return plain(&label);
            }
        }
        plain(
            node.attr("aria-label")
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(contents),
        )
    }
}
fn aria_hidden(n: &Node) -> bool {
    n.attr("aria-hidden")
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"))
}
fn hidden(n: &Node) -> bool {
    n.attr("hidden").is_some() || aria_hidden(n)
}
fn separator(out: &mut String) {
    if !out.is_empty() && !out.ends_with(char::is_whitespace) {
        out.push(' ');
    }
}
fn referenced_text(doc: &Document, root: Id) -> String {
    enum Next {
        Node(Id),
        Space,
    }
    // A directly referenced hidden label is intentional. Ignore incidental
    // aria-hidden descendants when the label itself is not hidden.
    let show_hidden = hidden(&doc.nodes[root]);
    let mut stack = vec![Next::Node(root)];
    let mut text = String::new();
    let mut remaining = 128usize;
    while let Some(item) = stack.pop() {
        let Next::Node(id) = item else {
            separator(&mut text);
            continue;
        };
        if remaining == 0 || text.len() >= 1024 {
            break;
        }
        remaining -= 1;
        let n = &doc.nodes[id];
        if matches!(n.tag(), "script" | "style" | "head" | "template")
            || (id != root && hidden(n) && !show_hidden)
        {
            continue;
        }
        if let Kind::Text(s) = &n.kind {
            text.extend(s.chars().take(256));
            continue;
        }
        if let Some(known) = n
            .attr("aria-label")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                if n.tag() == "img" {
                    n.attr("alt")
                } else {
                    None
                }
            })
        {
            separator(&mut text);
            text.extend(known.chars().take(256));
            separator(&mut text);
            continue;
        }
        if matches!(
            n.tag(),
            "address" | "article" | "blockquote" | "br" | "div" | "li" | "p" | "section"
        ) {
            separator(&mut text);
            stack.push(Next::Space);
        }
        stack.extend(
            n.children
                .iter()
                .take(remaining)
                .rev()
                .copied()
                .map(Next::Node),
        );
    }
    plain(&text)
}
pub(crate) fn build(doc: &Document, choices: &controls::Book, sc: &mut Scene) {
    let mut names = Names::new(doc);
    let mut ancestry = Vec::<Ancestry>::with_capacity(doc.nodes.len());
    for (id, n) in doc.nodes.iter().enumerate() {
        let mut a = n
            .parent
            .and_then(|p| ancestry.get(p))
            .copied()
            .unwrap_or_default();
        if aria_hidden(n) {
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
    let checkbox_bounds: HashMap<_, _> = sc
        .choices
        .iter()
        .filter(|c| c.kind == crate::controls::ChoiceKind::Checkbox)
        .map(|c| (c.node_id(), c.rect))
        .collect();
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
            // The six-pixel gutter is clickable only for a genuinely associated
            // label sharing the row. It does not enlarge the visual checkbox,
            // intercept another link or turn unrelated neighbouring text into a label.
            if let Some(b) = checkbox_bounds.get(&c) {
                let (left, right) = if rect.x >= b.x + b.w {
                    (b.x + b.w, rect.x)
                } else {
                    (rect.x + rect.w, b.x)
                };
                let top = b.y.max(rect.y);
                let bottom = (b.y + b.h).min(rect.y + rect.h);
                if (1..=6).contains(&(right - left)) && bottom > top {
                    sc.choice_aliases.push((
                        Rect {
                            x: left,
                            y: top,
                            w: right - left,
                            h: bottom - top,
                        },
                        c,
                    ));
                }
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
            let name = names.name(n, &label.value);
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
        let name = names.name(n, fallback);
        c.label = (!name.is_empty()).then_some(name);
    }
    let link_names = sc
        .keyboard_links()
        .iter()
        .filter_map(|t| {
            if ancestry[t.id].hidden {
                return None;
            }
            let n = &doc.nodes[t.id];
            let label = links.get(&t.id).map(|p| p.value.as_str()).unwrap_or("");
            let name = names.name(n, label);
            (!name.is_empty()).then_some((t.id, name))
        })
        .collect::<Vec<_>>();
    for (id, name) in link_names {
        sc.set_link_name(id, name);
    }
}
