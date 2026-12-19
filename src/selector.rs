//! A deliberately bounded static selector subset. Parent-only chains use a
//! compact ancestor walk; sibling chains revisit no candidate for a step.
//! No stylesheet can execute code here.
use crate::dom::{Document, Id, Kind, Node};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
enum Relation {
    Descendant,
    Child,
    Adjacent,
    FollowingSibling,
}
#[derive(Clone, Debug)]
enum AttrOp {
    Present,
    Exact(String),
    Token(String),
    Prefix(String),
    Suffix(String),
    Substring(String),
    Language(String),
}
#[derive(Clone, Debug)]
struct Attr {
    key: String,
    op: AttrOp,
    fold: bool,
}
impl Attr {
    fn allows(&self, n: &Node) -> bool {
        let Some(v) = n.attr(&self.key) else {
            return false;
        };
        let eq = |a: &str, b: &str| {
            if self.fold {
                a.eq_ignore_ascii_case(b)
            } else {
                a == b
            }
        };
        let folded;
        let v = if self.fold
            && !matches!(
                &self.op,
                AttrOp::Present | AttrOp::Exact(_) | AttrOp::Token(_)
            ) {
            folded = v.to_ascii_lowercase();
            folded.as_str()
        } else {
            v
        };
        match &self.op {
            AttrOp::Present => true,
            AttrOp::Exact(w) => eq(v, w),
            AttrOp::Token(w) => {
                !w.is_empty() && v.split_ascii_whitespace().any(|token| eq(token, w))
            }
            AttrOp::Prefix(w) => !w.is_empty() && v.starts_with(w),
            AttrOp::Suffix(w) => !w.is_empty() && v.ends_with(w),
            AttrOp::Substring(w) => !w.is_empty() && v.contains(w),
            AttrOp::Language(w) => {
                v == w || v.strip_prefix(w).is_some_and(|tail| tail.starts_with('-'))
            }
        }
    }
}
#[derive(Clone, Copy, Debug)]
enum Nth {
    Odd,
    Even,
    Index(usize),
}
#[derive(Clone, Debug, Default)]
struct Part {
    tag: Option<String>,
    ids: Vec<String>,
    classes: Vec<String>,
    attrs: Vec<Attr>,
    root: bool,
    link: bool,
    empty: bool,
    first: bool,
    last: bool,
    nth: Option<Nth>,
}
impl Part {
    fn has(&self, d: &Document, id: Id) -> bool {
        let n = &d.nodes[id];
        let regular = is_element(n)
            && self
                .tag
                .as_ref()
                .map_or(true, |t| n.tag().eq_ignore_ascii_case(t))
            && self.ids.iter().all(|i| n.attr("id") == Some(i))
            && self.classes.iter().all(|class| {
                n.attr("class")
                    .is_some_and(|s| s.split_ascii_whitespace().any(|c| c == class))
            })
            && self.attrs.iter().all(|at| at.allows(n))
            && (!self.link || matches!(n.tag(), "a" | "area" | "link") && n.attr("href").is_some())
            && (!self.empty || n.children.is_empty())
            && (!self.root || n.parent.is_some_and(|p| d.nodes[p].tag() == "#document"));
        if !regular {
            return false;
        }
        if !(self.first || self.last || self.nth.is_some()) {
            return true;
        }
        let position = n.siblings.ordinal;
        if position == 0
            || (self.first && position != 1)
            || (self.last && position != n.siblings.count)
        {
            return false;
        }
        if let Some(nth) = self.nth {
            return match nth {
                Nth::Odd => position % 2 == 1,
                Nth::Even => position % 2 == 0,
                Nth::Index(i) => i == position as usize,
            };
        }
        true
    }
}
fn is_element(n: &Node) -> bool {
    matches!(n.kind, Kind::Element { .. }) && n.tag() != "#document"
}
/// One predicate that must be true of any candidate for this selector.
pub(crate) enum SelectorKey<'a> {
    Id(&'a str),
    Class(&'a str),
    Tag(&'a str),
    Other,
}
#[derive(Clone, Debug)]
pub(crate) struct Selector {
    parts: Vec<Part>,
    seams: Vec<Relation>,
    pub(crate) rank: (u16, u16, u16),
}
fn word(b: &[u8], i: &mut usize) -> Option<String> {
    let start = *i;
    while b
        .get(*i)
        .is_some_and(|c| c.is_ascii_alphanumeric() || *c >= 128 || matches!(c, b'-' | b'_'))
    {
        *i += 1;
    }
    (*i > start).then(|| String::from_utf8_lossy(&b[start..*i]).into_owned())
}
fn spaces(b: &[u8], i: &mut usize) -> bool {
    let before = *i;
    while b.get(*i).is_some_and(u8::is_ascii_whitespace) {
        *i += 1
    }
    *i > before
}
fn attr(b: &[u8], i: &mut usize) -> Option<Attr> {
    *i += 1;
    spaces(b, i);
    let key = word(b, i)?.to_ascii_lowercase();
    spaces(b, i);
    if b.get(*i) == Some(&b']') {
        *i += 1;
        return Some(Attr {
            key,
            op: AttrOp::Present,
            fold: false,
        });
    }
    let op = b.get(*i).copied()?;
    if matches!(op, b'~' | b'^' | b'$' | b'*' | b'|') {
        *i += 1;
    }
    if b.get(*i) != Some(&b'=') {
        return None;
    }
    *i += 1;
    spaces(b, i);
    let v = if let Some(&q @ (b'\'' | b'"')) = b.get(*i) {
        *i += 1;
        let start = *i;
        while b.get(*i).is_some_and(|&c| c != q && c != b'\\') {
            *i += 1;
        }
        if b.get(*i) != Some(&q) {
            return None;
        }
        let v = std::str::from_utf8(&b[start..*i]).ok()?.to_owned();
        *i += 1;
        v
    } else {
        word(b, i)?
    };
    let mut fold = false;
    if spaces(b, i) {
        if b.get(*i)
            .is_some_and(|c| matches!(c, b'I' | b'i' | b'S' | b's'))
        {
            fold = matches!(b[*i], b'I' | b'i');
            *i += 1;
            spaces(b, i);
        }
    }
    if b.get(*i) != Some(&b']') {
        return None;
    }
    *i += 1;
    Some(Attr {
        key,
        op: match op {
            b'~' => AttrOp::Token(v),
            b'=' => AttrOp::Exact(v),
            op => {
                let val = if fold { v.to_ascii_lowercase() } else { v };
                match op {
                    b'^' => AttrOp::Prefix(val),
                    b'$' => AttrOp::Suffix(val),
                    b'*' => AttrOp::Substring(val),
                    b'|' => AttrOp::Language(val),
                    _ => return None,
                }
            }
        },
        fold,
    })
}
fn nth(b: &[u8], i: &mut usize) -> Option<Nth> {
    if b.get(*i) != Some(&b'(') {
        return None;
    }
    *i += 1;
    let begin = *i;
    while b.get(*i).is_some_and(|c| *c != b')') {
        *i += 1;
    }
    if b.get(*i) != Some(&b')') {
        return None;
    }
    let text = std::str::from_utf8(&b[begin..*i])
        .ok()?
        .trim()
        .to_ascii_lowercase();
    *i += 1;
    Some(match text.as_str() {
        "odd" => Nth::Odd,
        "even" => Nth::Even,
        _ => Nth::Index(text.parse().ok()?),
    })
}
impl Selector {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        if text.len() > 512 {
            return None;
        }
        let b = text.trim().as_bytes();
        let mut i = 0;
        let mut s = Self {
            parts: vec![],
            seams: vec![],
            rank: (0, 0, 0),
        };
        while i < b.len() {
            if s.parts.len() >= 16 {
                return None;
            }
            let mut p = Part::default();
            let start = i;
            if b[i] == b'*' {
                i += 1;
            } else if b[i].is_ascii_alphabetic() || b[i] >= 128 {
                p.tag = word(b, &mut i).map(|name| name.to_ascii_lowercase());
                s.rank.2 += 1;
            }
            loop {
                match b.get(i).copied() {
                    Some(b'[') => {
                        p.attrs.push(attr(b, &mut i)?);
                        s.rank.1 += 1;
                    }
                    Some(c @ (b'.' | b'#' | b':')) => {
                        i += 1;
                        let name = word(b, &mut i)?;
                        match c {
                            b'.' => {
                                p.classes.push(name);
                                s.rank.1 += 1;
                            }
                            b'#' => {
                                p.ids.push(name);
                                s.rank.0 += 1;
                            }
                            _ => {
                                match name.to_ascii_lowercase().as_str() {
                                    "root" => p.root = true,
                                    "any-link" | "link" => p.link = true,
                                    "empty" => p.empty = true,
                                    "first-child" => p.first = true,
                                    "last-child" => p.last = true,
                                    "nth-child" => p.nth = Some(nth(b, &mut i)?),
                                    _ => return None,
                                }
                                s.rank.1 += 1;
                            }
                        }
                    }
                    _ => break,
                }
            }
            if i == start {
                return None;
            }
            s.parts.push(p);
            let spaced = spaces(b, &mut i);
            if i == b.len() {
                break;
            }
            if let Some(relation) = match b[i] {
                b'>' => Some(Relation::Child),
                b'+' => Some(Relation::Adjacent),
                b'~' => Some(Relation::FollowingSibling),
                _ => None,
            } {
                i += 1;
                spaces(b, &mut i);
                if i == b.len() {
                    return None;
                }
                s.seams.push(relation);
            } else if spaced {
                s.seams.push(Relation::Descendant);
            } else {
                return None;
            }
        }
        (!s.parts.is_empty() && s.seams.len() + 1 == s.parts.len()).then_some(s)
    }
    pub(crate) fn key(&self) -> SelectorKey<'_> {
        let p = self.parts.last().expect("parsed selector is nonempty");
        if let Some(id) = p.ids.first() {
            SelectorKey::Id(id)
        } else if let Some(class) = p.classes.first() {
            SelectorKey::Class(class)
        } else if let Some(tag) = &p.tag {
            SelectorKey::Tag(tag)
        } else {
            SelectorKey::Other
        }
    }
    pub(crate) fn matches(&self, d: &Document, id: Id) -> bool {
        let last = self.parts.len() - 1;
        if !self.parts[last].has(d, id) {
            return false;
        }
        if last == 0 {
            return true;
        }
        if self
            .seams
            .iter()
            .any(|r| matches!(r, Relation::Adjacent | Relation::FollowingSibling))
        {
            return self.matches_siblings(d, id);
        }
        let mut chain = Vec::with_capacity(16);
        let mut p = d.nodes[id].parent;
        while let Some(parent) = p {
            chain.push(parent);
            p = d.nodes[parent].parent
        }
        let mut reachable = vec![true; 1];
        reachable.resize(chain.len() + 1, false);
        for i in (0..last).rev() {
            let mut next = vec![false; reachable.len()];
            let mut any = false;
            for (j, &ancestor) in chain.iter().enumerate() {
                any |= reachable[j];
                let via = match self.seams[i] {
                    Relation::Child => reachable[j],
                    Relation::Descendant => any,
                    _ => unreachable!("sibling combinators use the general walker"),
                };
                next[j + 1] = via && self.parts[i].has(d, ancestor);
            }
            if !next.contains(&true) {
                return false;
            }
            reachable = next;
        }
        true
    }

    fn matches_siblings(&self, d: &Document, id: Id) -> bool {
        let mut frontier = vec![id];
        for i in (0..self.seams.len()).rev() {
            let rel = self.seams[i];
            let step = |at: Id| match rel {
                Relation::Child | Relation::Descendant => d.nodes[at].parent,
                Relation::Adjacent | Relation::FollowingSibling => d.nodes[at].siblings.previous,
            };
            let mut visited = BTreeSet::new();
            let mut next = Vec::new();
            for here in frontier {
                let mut candidate = step(here);
                while let Some(at) = candidate {
                    // For a fixed relation, any exhausted branch shares all its
                    // remaining candidates with the previously visited branch.
                    if !visited.insert(at) {
                        break;
                    }
                    if self.parts[i].has(d, at) {
                        next.push(at);
                    }
                    match rel {
                        Relation::Child | Relation::Adjacent => break,
                        Relation::Descendant | Relation::FollowingSibling => candidate = step(at),
                    }
                }
            }
            if next.is_empty() {
                return false;
            }
            frontier = next;
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sibling_chains_use_only_elements_and_preserve_scope() {
        let d = Document::parse("<main><h2 class=section>One</h2> stray <!-- note --><div><p><a id=record href=read>Read</a></p></div><aside><a id=other>Other</a></aside></main><footer><div><p><a id=separate href=x>Separate</a></p></div></footer>").unwrap();
        let id = |wanted| {
            d.nodes
                .iter()
                .position(|n| n.attr("id") == Some(wanted))
                .unwrap()
        };
        for (s, who, expect) in [
            ("h2.section + div > p a:any-link", "record", true),
            ("h2 ~ aside > a", "other", true),
            ("h2 + aside > a", "other", false),
            ("h2 ~ div a", "separate", false),
            ("aside > a:any-link", "other", false),
            ("h2 + div:empty a", "record", false),
            ("main > h2 ~ :last-child a", "other", true),
        ] {
            assert_eq!(
                Selector::parse(s).unwrap().matches(&d, id(who)),
                expect,
                "{s}"
            );
        }
    }

    #[test]
    fn combinators_use_the_full_ancestry() {
        let d=Document::parse("<main id='x'><section><section><p class='note featured'><em>tag</em></p></section></section></main>").unwrap();
        let em = d.nodes.iter().position(|n| n.tag() == "em").unwrap();
        for s in [
            "main#x > section section > p.note.featured em:first-child",
            "main > section em",
            ":root main em",
            "em",
        ] {
            assert!(Selector::parse(s).unwrap().matches(&d, em), "{s}");
        }
        for s in ["main > em", "main > section > p em", "main#other em"] {
            assert!(!Selector::parse(s).unwrap().matches(&d, em), "{s}");
        }
        for s in ["a +", "a >", "a::before", "[hidden"] {
            assert!(Selector::parse(s).is_none(), "{s}");
        }
    }
}
