use crate::{
    css::{Align, Color, Display, Sheet, Style, WhiteSpace},
    dom::{Document, Id, Kind},
    font,
    resource::{self, Image},
};
use std::{collections::HashMap, path::Path, rc::Rc};
use unicode_segmentation::UnicodeSegmentation;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Rect {
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}
#[derive(Debug)]
pub enum Op {
    Rect(Rect, Color),
    Text {
        rect: Rect,
        baseline: i32,
        text: String,
        style: Style,
    },
    Image(Rect, Rc<Image>),
}
#[derive(Debug)]
pub struct Scene {
    pub canvas: Option<Color>,
    pub width: i32,
    pub height: i32,
    pub ops: Vec<Op>,
    pub links: Vec<(Rect, String)>,
    anchors: HashMap<String, i32>,
    pub warnings: Vec<String>,
}
impl Scene {
    pub fn anchor(&self, fragment: &str) -> Option<i32> {
        if fragment.is_empty() || fragment.eq_ignore_ascii_case("top") {
            return Some(0);
        }
        self.anchors.get(fragment).copied()
    }
    pub fn hit(&self, x: i32, y: i32) -> Option<&str> {
        self.links
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, l)| l.as_str())
    }
}
enum Item {
    Word(String, Style),
    Image(Rc<Image>, i32, i32),
}
struct Flow {
    left: i32,
    width: i32,
    x: i32,
    y: i32,
    items: Vec<(i32, Item, Option<String>)>,
    ascent: i32,
    descent: i32,
    space: bool,
    align: Align,
}
impl Flow {
    fn new(left: i32, y: i32, width: i32) -> Self {
        Self {
            left,
            width: width.max(1),
            x: 0,
            y,
            items: vec![],
            ascent: 0,
            descent: 0,
            space: false,
            align: Align::Left,
        }
    }
    fn flush(&mut self, sc: &mut Scene) {
        let remaining = (self.width - self.x).max(0);
        let offset = match self.align {
            Align::Left => 0,
            Align::Center => remaining / 2,
            Align::Right => remaining,
        };
        for (x, i, link) in self.items.drain(..) {
            let x = x + self.left + offset;
            let (op, r) = match i {
                Item::Word(t, s) => {
                    let r = Rect {
                        x,
                        y: self.y + self.ascent - s.font,
                        w: font::measure(&t, s.font),
                        h: s.font + s.font / 3,
                    };
                    (
                        Op::Text {
                            rect: r,
                            baseline: self.y + self.ascent,
                            text: t,
                            style: s,
                        },
                        r,
                    )
                }
                Item::Image(im, w, h) => {
                    let r = Rect {
                        x,
                        y: self.y + self.ascent - h,
                        w,
                        h,
                    };
                    (Op::Image(r, im), r)
                }
            };
            sc.ops.push(op);
            if let Some(link) = link {
                sc.links.push((r, link))
            }
        }
        self.y += self.ascent + self.descent;
        self.x = 0;
        self.ascent = 0;
        self.descent = 0;
        self.space = false
    }
    fn add(&mut self, item: Item, link: Option<&str>, sc: &mut Scene) {
        let (w, a, d, space) = match &item {
            Item::Word(t, s) => {
                let leading = s.leading.for_font(s.font);
                (
                    font::measure(t, s.font),
                    s.font,
                    leading - s.font,
                    font::advance(' ', s.font),
                )
            }
            Item::Image(_, w, h) => (*w, *h, 0, 4),
        };
        let mut gap = if self.space && self.x > 0 { space } else { 0 };
        let wrap = match &item {
            Item::Word(_, s) => matches!(s.whitespace, WhiteSpace::Normal | WhiteSpace::PreWrap),
            _ => true,
        };
        if wrap && self.x > 0 && self.x + gap + w > self.width {
            self.flush(sc);
            gap = 0
        }
        self.x += gap;
        self.items.push((self.x, item, link.map(str::to_owned)));
        self.x += w;
        self.ascent = self.ascent.max(a);
        self.descent = self.descent.max(d);
        self.space = false;
    }
    fn word(&mut self, t: &str, s: &Style, link: Option<&str>, sc: &mut Scene) {
        if t.is_empty() {
            return;
        }
        if matches!(s.whitespace, WhiteSpace::Pre | WhiteSpace::NoWrap)
            || font::measure(t, s.font) <= self.width
        {
            self.add(Item::Word(t.into(), s.clone()), link, sc);
            return;
        }
        if self.x > 0 {
            self.flush(sc)
        }
        let mut part = String::new();
        let mut width = 0;
        for cluster in t.graphemes(true) {
            let adv = font::measure(cluster, s.font);
            if width + adv > self.width && !part.is_empty() {
                self.add(Item::Word(std::mem::take(&mut part), s.clone()), link, sc);
                self.flush(sc);
                width = 0
            }
            part.push_str(cluster);
            width += adv
        }
        if !part.is_empty() {
            self.add(Item::Word(part, s.clone()), link, sc)
        }
    }
    fn text(&mut self, t: &str, s: &Style, link: Option<&str>, sc: &mut Scene) {
        if matches!(s.whitespace, WhiteSpace::Pre | WhiteSpace::PreWrap) {
            let expanded = t.replace('\t', "    ");
            let mut rows = expanded.split('\n').peekable();
            while let Some(row) = rows.next() {
                if s.whitespace == WhiteSpace::Pre {
                    self.word(row, s, link, sc);
                } else {
                    for run in row.split_inclusive(' ') {
                        self.word(run, s, link, sc);
                    }
                }
                if rows.peek().is_some() {
                    if self.items.is_empty() {
                        self.y += s.leading.for_font(s.font)
                    } else {
                        self.flush(sc)
                    }
                }
            }
            return;
        }
        let mut start = 0;
        for (i, c) in t.char_indices() {
            if c.is_ascii_whitespace() {
                self.word(&t[start..i], s, link, sc);
                self.space = true;
                start = i + c.len_utf8()
            }
        }
        self.word(&t[start..], s, link, sc)
    }
}
struct Builder<'a> {
    d: &'a Document,
    sheet: Sheet,
    sc: Scene,
    root: &'a Path,
    page: &'a Path,
    images: HashMap<String, Option<Rc<Image>>>,
}
impl Builder<'_> {
    fn node(&mut self, id: Id, ps: &Style, link: Option<&str>, f: &mut Flow) {
        let n = &self.d.nodes[id];
        if let Kind::Text(t) = &n.kind {
            f.text(t, ps, link, &mut self.sc);
            return;
        }
        let s = self.sheet.style(self.d, id, ps);
        if matches!(n.tag(), "html" | "body") && self.sc.canvas.is_none() {
            self.sc.canvas = s.bg;
        }
        if s.display == Display::None {
            return;
        }
        let href = if n.tag() == "a" {
            n.attr("href").or(link)
        } else {
            link
        };
        if n.tag() == "br" {
            if f.items.is_empty() {
                f.y += s.font + s.font / 3
            } else {
                f.flush(&mut self.sc)
            }
            return;
        }
        if n.tag() == "img" {
            let src = n.attr("src").unwrap_or("");
            let im = self
                .images
                .entry(src.to_owned())
                .or_insert_with(|| {
                    resource::local(self.root, self.page, src)
                        .ok()
                        .and_then(|p| Image::load(&p).ok())
                        .map(Rc::new)
                })
                .clone();
            if let Some(im) = im {
                let desired = n
                    .attr("width")
                    .and_then(|a| a.parse().ok())
                    .unwrap_or(im.width as i32);
                let want = s.box_model.image_width(f.width, s.font, desired);
                let req_h = n
                    .attr("height")
                    .and_then(|a| a.parse::<i32>().ok())
                    .unwrap_or((im.height as i32 * want / im.width as i32).max(1))
                    .clamp(1, 2048);
                let w = want.min(f.width);
                let h = (req_h * w / want).max(1);
                f.add(Item::Image(im, w, h), href, &mut self.sc);
            } else {
                self.sc.warnings.push(format!("Unavailable image: {src}"));
                f.text(n.attr("alt").unwrap_or("[image]"), &s, href, &mut self.sc)
            }
            return;
        }
        if s.display == Display::Block {
            f.flush(&mut self.sc);
            let used = s.box_model.block(f.width, s.font);
            let width = used.outer_w;
            let x = f.left + used.margin_l;
            let y = f.y + used.margin_t;
            if let Some(anchor) = n.attr("id").filter(|s| !s.is_empty()) {
                self.sc.anchors.entry(anchor.to_string()).or_insert(y);
            }
            let ix = self.sc.ops.len();
            if let Some(c) = s.bg {
                self.sc.ops.push(Op::Rect(
                    Rect {
                        x,
                        y,
                        w: width,
                        h: 0,
                    },
                    c,
                ))
            }
            let mut b = Flow::new(
                x + used.pad[3],
                y + used.pad[0],
                width - used.pad[3] - used.pad[1],
            );
            b.align = s.align;
            for &child in &n.children {
                self.node(child, &s, href, &mut b)
            }
            b.flush(&mut self.sc);
            let h = b.y + used.pad[2] - y;
            if s.bg.is_some() {
                if let Op::Rect(rect, _) = &mut self.sc.ops[ix] {
                    rect.h = h
                }
            }
            f.y = y + h + used.margin_b;
        } else {
            for &child in &n.children {
                self.node(child, &s, href, f)
            }
        }
    }
}
pub fn layout(d: &Document, width: i32, root: &Path, page: &Path) -> Scene {
    let width = width.clamp(1, 4096);
    let (sheet, warnings) = Sheet::document(d, root, page, width);
    let mut b = Builder {
        d,
        sheet,
        sc: Scene {
            canvas: None,
            width,
            height: 0,
            ops: vec![],
            links: vec![],
            anchors: HashMap::new(),
            warnings,
        },
        root,
        page,
        images: HashMap::new(),
    };
    let mut flow = Flow::new(0, 0, width);
    b.node(0, &Style::default(), None, &mut flow);
    flow.flush(&mut b.sc);
    b.sc.height = flow.y;
    b.sc
}
