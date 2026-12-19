//! The engine's owned document tree. html5ever handles static HTML tokenization and
//! tree construction, not style, script execution, resource loading, layout or rendering.
use html5ever::{
    interface::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink},
    tendril::{StrTendril, TendrilSink},
    Attribute, ParseOpts, QualName,
};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    rc::{Rc, Weak},
};

pub type Id = usize;
const MAX_DOCUMENT_BYTES: usize = 2_000_000;
const MAX_RAW_NODES: usize = 65_536;
const MAX_PROJECTED_NODES: usize = 50_000;
const INPUT_CHUNK: usize = 4_096;
#[derive(Debug, Clone)]
pub enum Kind {
    Element {
        tag: String,
        attrs: BTreeMap<String, String>,
    },
    Text(String),
}
#[derive(Debug)]
pub struct Node {
    pub kind: Kind,
    pub children: Vec<Id>,
    pub parent: Option<Id>,
    pub(crate) siblings: ElementSiblings,
}
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ElementSiblings {
    pub(crate) previous: Option<Id>,
    pub(crate) ordinal: u32,
    pub(crate) count: u32,
}
impl Node {
    pub fn tag(&self) -> &str {
        match &self.kind {
            Kind::Element { tag, .. } => tag,
            _ => "",
        }
    }
    pub fn attr(&self, k: &str) -> Option<&str> {
        match &self.kind {
            Kind::Element { attrs, .. } => attrs.get(k).map(String::as_str),
            _ => None,
        }
    }
}
#[derive(Debug)]
pub struct Document {
    pub nodes: Vec<Node>,
}
impl Document {
    pub fn parse(html: &str) -> Result<Self, String> {
        if html.len() > MAX_DOCUMENT_BYTES {
            return Err("Document exceeds 2 MB".into());
        }
        let mut opts = ParseOpts::default();
        opts.tree_builder.scripting_enabled = false;
        let mut parser = html5ever::parse_document(Collect::new(), opts);
        let html = html.strip_prefix('\u{feff}').unwrap_or(html);
        let mut first = 0;
        while first < html.len() {
            let mut last = (first + INPUT_CHUNK).min(html.len());
            while !html.is_char_boundary(last) {
                last -= 1;
            }
            parser.process(StrTendril::from(&html[first..last]));
            // Keep the genuine HTML tokenizer and parser state between input
            // chunks. Never invent/truncate the DOM silently, and count hidden
            // nodes (comments and templates) before projection.
            if parser.tokenizer.sink.sink.allocated.borrow().len() > MAX_RAW_NODES {
                return Err("Document exceeds parser node budget".into());
            }
            first = last;
        }
        parser.finish()
    }
    pub fn text(&self, id: Id) -> String {
        let mut stack = vec![id];
        let mut text = String::new();
        while let Some(i) = stack.pop() {
            match &self.nodes[i].kind {
                Kind::Text(s) => text.push_str(s),
                _ => stack.extend(self.nodes[i].children.iter().copied().rev()),
            }
        }
        text
    }
}

type Handle = Rc<Raw>;
struct Raw {
    kind: RawKind,
    parent: RefCell<Weak<Raw>>,
    kids: RefCell<Vec<Handle>>,
}
enum RawKind {
    Document,
    Ignored,
    Text(RefCell<StrTendril>),
    El {
        name: QualName,
        attrs: RefCell<Vec<Attribute>>,
        template: Option<Handle>,
        integration_point: bool,
    },
}
fn raw(kind: RawKind) -> Handle {
    Rc::new(Raw {
        kind,
        parent: RefCell::new(Weak::new()),
        kids: RefCell::new(vec![]),
    })
}
fn detach(node: &Handle) {
    if let Some(parent) = node.parent.take().upgrade() {
        parent.kids.borrow_mut().retain(|n| !Rc::ptr_eq(n, node));
    }
}
struct Collect {
    doc: Handle,
    // Keep an arena's worth of strong references until all child edges can be
    // removed iteratively, including when a very deep fixture is rejected.
    allocated: RefCell<Vec<Handle>>,
}
impl Collect {
    fn new() -> Self {
        let doc = raw(RawKind::Document);
        Self {
            allocated: RefCell::new(vec![doc.clone()]),
            doc,
        }
    }
    fn alloc(&self, kind: RawKind) -> Handle {
        let n = raw(kind);
        self.allocated.borrow_mut().push(n.clone());
        n
    }
    fn insert(&self, parent: &Handle, before: Option<&Handle>, child: NodeOrText<Handle>) {
        // Detach before borrowing 'kids'; the old parent can be 'parent' itself.
        if let NodeOrText::AppendNode(n) = &child {
            detach(n);
        }
        let mut kids = parent.kids.borrow_mut();
        let pos = before
            .and_then(|b| kids.iter().position(|n| Rc::ptr_eq(n, b)))
            .unwrap_or(kids.len());
        let next = match child {
            NodeOrText::AppendNode(n) => n,
            NodeOrText::AppendText(text) => {
                if let Some(last) = pos.checked_sub(1).and_then(|i| kids.get(i)) {
                    if let RawKind::Text(previous) = &last.kind {
                        previous.borrow_mut().push_tendril(&text);
                        return;
                    }
                }
                self.alloc(RawKind::Text(RefCell::new(text)))
            }
        };
        next.parent.replace(Rc::downgrade(parent));
        kids.insert(pos, next);
    }
    fn finish_tree(&self) -> Result<Document, String> {
        if self.allocated.borrow().len() > MAX_RAW_NODES {
            return Err("Document exceeds parser node budget".into());
        }
        let mut d = Document { nodes: Vec::new() };
        let mut queue = vec![(self.doc.clone(), None::<Id>, 0usize)];
        while let Some((src, parent, depth)) = queue.pop() {
            let kind = match &src.kind {
                RawKind::Ignored => continue,
                RawKind::Document => Kind::Element {
                    tag: "#document".into(),
                    attrs: BTreeMap::new(),
                },
                RawKind::Text(t) => Kind::Text(t.borrow().to_string()),
                RawKind::El { name, attrs, .. } => {
                    // MathML/SVG are parsed for correct HTML boundary recovery,
                    // but do not enter the current renderer's HTML-only DOM.
                    if name.ns != html5ever::ns!(html) {
                        continue;
                    }
                    Kind::Element {
                        tag: name.local.to_string(),
                        attrs: attrs
                            .borrow()
                            .iter()
                            .filter(|a| a.name.ns == html5ever::ns!())
                            .map(|a| (a.name.local.to_string(), a.value.to_string()))
                            .collect(),
                    }
                }
            };
            if depth > 160 {
                return Err("Fixture nesting exceeds 160".into());
            }
            let id = d.nodes.len();
            if id >= MAX_PROJECTED_NODES {
                return Err("Fixture exceeds node budget".into());
            }
            d.nodes.push(Node {
                kind,
                children: vec![],
                parent,
                siblings: ElementSiblings::default(),
            });
            if let Some(p) = parent {
                d.nodes[p].children.push(id);
            }
            queue.extend(
                src.kids
                    .borrow()
                    .iter()
                    .rev()
                    .map(|n| (n.clone(), Some(id), depth + 1)),
            );
        }
        // IDs are parent-before-child after materialization. Precompute real
        // element sibling positions once; whitespace and comments do not count.
        for parent in 0..d.nodes.len() {
            let (parents, descendants) = d.nodes.split_at_mut(parent + 1);
            let children = &parents[parent].children;
            let at = |i| i - (parent + 1);
            let count = children
                .iter()
                .filter(|&&id| !descendants[at(id)].tag().is_empty())
                .count() as u32;
            let mut last = None;
            let mut ordinal = 0;
            for &id in children {
                let child = &mut descendants[at(id)];
                if child.tag().is_empty() {
                    continue;
                }
                ordinal += 1;
                child.siblings = ElementSiblings {
                    previous: last,
                    ordinal,
                    count,
                };
                last = Some(id);
            }
        }
        Ok(d)
    }
}
impl Drop for Collect {
    fn drop(&mut self) {
        for node in self.allocated.get_mut() {
            node.kids.borrow_mut().clear();
        }
    }
}
impl TreeSink for Collect {
    type Handle = Handle;
    type Output = Result<Document, String>;
    type ElemName<'a>
        = &'a QualName
    where
        Self: 'a;
    fn finish(self) -> Self::Output {
        self.finish_tree()
    }
    fn get_document(&self) -> Handle {
        self.doc.clone()
    }
    fn parse_error(&self, _: Cow<'static, str>) {}
    fn set_quirks_mode(&self, _: QuirksMode) {}
    fn elem_name<'a>(&'a self, target: &'a Handle) -> &'a QualName {
        match &target.kind {
            RawKind::El { name, .. } => name,
            _ => unreachable!("parser contract: element handle"),
        }
    }
    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        self.alloc(RawKind::El {
            name,
            attrs: RefCell::new(attrs),
            template: flags.template.then(|| self.alloc(RawKind::Document)),
            integration_point: flags.mathml_annotation_xml_integration_point,
        })
    }
    fn get_template_contents(&self, target: &Handle) -> Handle {
        match &target.kind {
            RawKind::El {
                template: Some(c), ..
            } => c.clone(),
            _ => unreachable!("parser contract: template handle"),
        }
    }
    fn is_mathml_annotation_xml_integration_point(&self, target: &Handle) -> bool {
        matches!(
            target.kind,
            RawKind::El {
                integration_point: true,
                ..
            }
        )
    }
    fn create_comment(&self, _: StrTendril) -> Handle {
        self.alloc(RawKind::Ignored)
    }
    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Handle {
        self.alloc(RawKind::Ignored)
    }
    fn same_node(&self, x: &Handle, y: &Handle) -> bool {
        Rc::ptr_eq(x, y)
    }
    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        self.insert(parent, None, child);
    }
    fn append_before_sibling(&self, sibling: &Handle, child: NodeOrText<Handle>) {
        let parent = sibling.parent.borrow().upgrade();
        if let Some(parent) = parent {
            self.insert(&parent, Some(sibling), child);
        }
    }
    fn append_based_on_parent_node(&self, el: &Handle, prev: &Handle, child: NodeOrText<Handle>) {
        let parent = el.parent.borrow().upgrade();
        if let Some(parent) = parent {
            self.insert(&parent, Some(el), child);
        } else {
            self.append(prev, child);
        }
    }
    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}
    fn add_attrs_if_missing(&self, target: &Handle, attrs: Vec<Attribute>) {
        if let RawKind::El { attrs: present, .. } = &target.kind {
            let mut present = present.borrow_mut();
            let mut seen: HashSet<_> = present.iter().map(|a| a.name.clone()).collect();
            present.extend(attrs.into_iter().filter(|a| seen.insert(a.name.clone())));
        }
    }
    fn remove_from_parent(&self, target: &Handle) {
        detach(target);
    }
    fn reparent_children(&self, node: &Handle, dest: &Handle) {
        let children = node.kids.take();
        let mut list = dest.kids.borrow_mut();
        for ch in children {
            ch.parent.replace(Rc::downgrade(dest));
            list.push(ch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn node<'a>(d: &'a Document, t: &str) -> &'a Node {
        d.nodes.iter().find(|n| n.tag() == t).unwrap()
    }
    #[test]
    fn implied_structure_and_entities() {
        let d = Document::parse("<p title='a > b'>Été &amp; air <b>♥</b></p>尾 &euro;").unwrap();
        assert_eq!(d.text(0), "Été & air ♥尾 €");
        assert_eq!(node(&d, "p").attr("title"), Some("a > b"));
        assert_eq!(d.nodes[d.nodes[0].children[0]].tag(), "html");
        assert_eq!(node(&d, "body").children.len(), 2);
    }
    #[test]
    fn void_comments_and_raw_text() {
        let d = Document::parse(
            "<!-- x --><style>p::before{content:'<i>&amp;'}</style>a<br>b<img src=x>c",
        )
        .unwrap();
        assert_eq!(node(&d, "body").children.len(), 5);
        let style = node(&d, "style");
        assert_eq!(d.text(style.children[0]), "p::before{content:'<i>&amp;'}");
    }
    #[test]
    fn literal_less() {
        assert_eq!(
            Document::parse("3 < 4 and &#65;").unwrap().text(0),
            "3 < 4 and A"
        );
    }
    #[test]
    fn automatic_paragraph_and_table_recovery() {
        let d = Document::parse("<!doctype html><p>one<p>two<table>stray<tr><td>cell</table>tail")
            .unwrap();
        let body = node(&d, "body");
        let kids = body
            .children
            .iter()
            .map(|i| d.nodes[*i].tag())
            .collect::<Vec<_>>();
        assert_eq!(kids, ["p", "p", "", "table", ""]);
        let tr = node(&d, "tr");
        assert_eq!(d.nodes[tr.parent.unwrap()].tag(), "tbody");
        let text = d.text(0);
        assert_eq!(text, "onetwostraycelltail");
    }
    #[test]
    fn stream_splits_utf8_and_html_tokens_without_a_visible_change() {
        let spaces = " ".repeat(INPUT_CHUNK - 4);
        let html = format!(
            "{spaces}<p title='三月' data-way='north &amp; west'>春 &amp; river <em>note</em></p>"
        );
        let d = Document::parse(&html).unwrap();
        assert_eq!(node(&d, "p").attr("title"), Some("三月"));
        assert_eq!(node(&d, "p").attr("data-way"), Some("north & west"));
        assert_eq!(d.text(0), "春 & river note");
        let spaces = " ".repeat(INPUT_CHUNK - 6);
        let html = format!("<pre>{spaces}春 river</pre>");
        let d = Document::parse(&html).unwrap();
        assert_eq!(d.text(0), format!("{spaces}春 river"));
    }

    #[test]
    fn raw_budget_covers_nodes_not_visible_in_the_final_document() {
        let ordinary = format!("{}<p>Notes</p>", "<!-- annotation -->".repeat(90));
        assert_eq!(Document::parse(&ordinary).unwrap().text(0), "Notes");
        let archive = format!("{}<p>Notes</p>", "<!-- note -->".repeat(MAX_RAW_NODES + 1));
        assert!(archive.len() < MAX_DOCUMENT_BYTES);
        assert!(Document::parse(&archive)
            .unwrap_err()
            .contains("parser node budget"));
    }

    #[test]
    fn template_not_rendered_and_depth_is_bounded() {
        let d = Document::parse("<template>not visible</template><p>visible</p>").unwrap();
        assert_eq!(d.text(0), "visible");
        assert!(Document::parse(&"<div>".repeat(512)).is_err());
    }
}
