use crate::assets_cache::Assets;
use crate::bidi::{self, Direction};
use crate::controls::{self, ChoiceControl, ChoiceKey, ChoiceKind};
use crate::grid::Tracks as GridTracks;
use crate::paint_bands::PaintBands;
use crate::table::Tracks;
use crate::text_selection::{self, Fragment, Join};
use crate::{
    box_model::{Length, Margin},
    flex::{self, Request},
};
use crate::{
    css::{Align, Color, Display, Marker, Sheet, Style, WhiteSpace},
    dom::{Document, Id, Kind},
    resource::Image,
};
use std::{
    cell::OnceCell,
    collections::HashMap,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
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
    Translucent(Rect, Color, u8),
    Frame {
        rect: Rect,
        fill: Option<Color>,
        fill_alpha: u8,
        stroke: Option<Color>,
        stroke_alpha: u8,
        thickness: i32,
        radius: i32,
    },
    Text {
        rect: Rect,
        baseline: i32,
        text: String,
        style: Style,
    },
    Image(Rect, Arc<Image>),
    /// A decorative vector, never a text run or a selectable character.
    Checkmark(Rect, Color, u8),
}
/// One keyboard-focusable anchor, regardless of how many lines or words it spans.
#[derive(Clone, Debug)]
pub struct LinkTarget {
    pub id: Id,
    pub href: String,
    pub rects: Vec<Rect>,
    pub accessible_name: Option<String>,
}
/// A local document control; the opaque key rejects use on another page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DisclosureKey {
    pub(crate) page: u64,
    pub(crate) node: Id,
}
#[derive(Clone, Debug)]
pub struct Disclosure {
    pub key: DisclosureKey,
    pub rect: Rect,
    pub label: String,
    pub open: bool,
}
impl Disclosure {
    /// DOM order of this disclosure in its current document only. The numeric
    /// index is not valid for activation without its opaque key.
    pub fn node_id(&self) -> Id {
        self.key.node
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageAction<'a> {
    Link(&'a str),
    Disclosure(DisclosureKey),
}
#[derive(Clone, Copy, Debug)]
pub struct FocusAction<'a> {
    pub id: Id,
    pub rects: &'a [Rect],
    pub action: PageAction<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interaction<'a> {
    Link(&'a str),
    Disclosure(DisclosureKey),
    Choice(ChoiceKey),
}
#[derive(Clone, Copy, Debug)]
pub struct KeyboardItem<'a> {
    pub id: Id,
    pub rects: &'a [Rect],
    pub interaction: Interaction<'a>,
}
#[derive(Debug)]
pub struct Scene {
    pub canvas: Option<Color>,
    pub width: i32,
    pub height: i32,
    pub(crate) ops: Vec<Op>,
    pub(crate) bands: Option<PaintBands>,
    pub(crate) text_fragments: Vec<Fragment>,
    has_responsive_images: bool,
    web_limit_exceeded: bool,
    pub(crate) image_fragments: Vec<(usize, usize, Rect)>,
    pub(crate) headings: Vec<crate::Heading>,
    pub(crate) choices: Vec<ChoiceControl>,
    pub(crate) choice_aliases: Vec<(Rect, Id)>,
    pub(crate) text_epoch: u64,
    pub(crate) search_index: OnceCell<crate::find::Index>,
    pub links: Vec<(Rect, String)>,
    anchors: HashMap<String, i32>,
    link_id_to_index: HashMap<Id, usize>,
    keyboard_links: Vec<LinkTarget>,
    disclosures: Vec<Disclosure>,
    pub warnings: Vec<String>,
}
impl Scene {
    pub fn web_limit_exceeded(&self) -> bool {
        self.web_limit_exceeded
    }
    fn empty(width: i32, warnings: Vec<String>, web_limit_exceeded: bool) -> Self {
        Self {
            canvas: None,
            width,
            height: 0,
            ops: vec![],
            bands: None,
            text_fragments: vec![],
            has_responsive_images: false,
            web_limit_exceeded,
            image_fragments: vec![],
            headings: vec![],
            choices: vec![],
            choice_aliases: vec![],
            text_epoch: text_selection::epoch(),
            search_index: OnceCell::new(),
            links: vec![],
            anchors: HashMap::new(),
            link_id_to_index: HashMap::new(),
            keyboard_links: vec![],
            disclosures: vec![],
            warnings,
        }
    }
    /// Whether a device-density change can request different local image bytes.
    pub fn has_responsive_images(&self) -> bool {
        self.has_responsive_images
    }
    pub fn choices(&self) -> &[ChoiceControl] {
        &self.choices
    }
    /// Link targets retain priority over a surrounding form label.
    pub fn interactive_at(&self, x: i32, y: i32) -> Option<Interaction<'_>> {
        if let Some(href) = self.hit(x, y) {
            return Some(Interaction::Link(href));
        }
        if let Some(c) = self.choices.iter().rev().find(|c| c.rect.contains(x, y)) {
            return Some(Interaction::Choice(c.key));
        }
        if let Some((_, id)) = self
            .choice_aliases
            .iter()
            .rev()
            .find(|(r, _)| r.contains(x, y))
        {
            if let Some(c) = self.choices.iter().find(|c| c.key.node == *id) {
                return Some(Interaction::Choice(c.key));
            }
        }
        self.disclosures
            .iter()
            .rev()
            .find(|d| d.rect.contains(x, y))
            .map(|d| Interaction::Disclosure(d.key))
    }
    pub fn keyboard_items(&self) -> Vec<KeyboardItem<'_>> {
        let mut v = self
            .keyboard_actions()
            .into_iter()
            .map(|t| KeyboardItem {
                id: t.id,
                rects: t.rects,
                interaction: match t.action {
                    PageAction::Link(s) => Interaction::Link(s),
                    PageAction::Disclosure(d) => Interaction::Disclosure(d),
                },
            })
            .chain(
                self.choices
                    .iter()
                    .filter(|c| !c.disabled)
                    .map(|c| KeyboardItem {
                        id: c.node_id(),
                        rects: std::slice::from_ref(&c.rect),
                        interaction: Interaction::Choice(c.key),
                    }),
            )
            .collect::<Vec<_>>();
        v.sort_by_key(|t| t.id);
        v
    }
    /// Visible semantic heading metadata in document order, not a platform accessibility tree.
    pub(crate) fn from_remote_projection(
        width: i32,
        height: Option<i32>,
        scale: f32,
        p: &crate::remote_projection::RemoteProjection,
    ) -> Self {
        let w = width.clamp(1, 4096);
        let mut scene = Self::empty(w, vec![], false);
        scene.height = p.page_height;
        scene.has_responsive_images = true;
        // A geometry change cannot reinterpret the old snapshot. The shell
        // asks the isolated process for a new frame at the new viewport.
        if w != p.css_width || height.is_some_and(|h| h != p.css_height) || scale != p.scale {
            return scene;
        }
        let doc = |r: Rect| Rect {
            y: r.y + p.offset,
            ..r
        };
        scene.ops.push(Op::Image(
            Rect {
                x: 0,
                y: p.offset,
                w: p.css_width,
                h: p.css_height,
            },
            p.image.clone(),
        ));
        for (i, l) in p.links.iter().enumerate() {
            if !l.destination.is_empty() {
                let id = i + 1;
                scene.add_link(doc(l.rect), id, l.destination.clone());
                if !l.label.is_empty() {
                    scene.set_link_name(id, l.label.clone());
                }
            }
        }
        scene
            .headings
            .extend(p.headings.iter().enumerate().map(|(i, h)| crate::Heading {
                id: 20_000 + i,
                level: h.level,
                name: h.label.clone(),
                bounds: doc(h.rect),
                fragment: None,
            }));
        scene
    }

    pub fn outline(&self) -> &[crate::Heading] {
        &self.headings
    }
    pub(crate) fn set_link_name(&mut self, id: usize, name: String) {
        if let Some(&i) = self.link_id_to_index.get(&id) {
            self.keyboard_links[i].accessible_name = Some(name);
        }
    }
    pub fn disclosures(&self) -> &[Disclosure] {
        &self.disclosures
    }
    /// Reading-order targets for the document's supported controls only.
    pub fn keyboard_actions(&self) -> Vec<FocusAction<'_>> {
        let mut v = self
            .keyboard_links
            .iter()
            .map(|link| FocusAction {
                id: link.id,
                rects: &link.rects,
                action: PageAction::Link(&link.href),
            })
            .chain(self.disclosures.iter().map(|d| FocusAction {
                id: d.key.node,
                rects: std::slice::from_ref(&d.rect),
                action: PageAction::Disclosure(d.key),
            }))
            .collect::<Vec<_>>();
        v.sort_by_key(|t| t.id);
        v
    }
    /// Follow an authored link before treating its enclosing summary as a toggle.
    pub fn action_at(&self, x: i32, document_y: i32) -> Option<PageAction<'_>> {
        self.hit(x, document_y).map(PageAction::Link).or_else(|| {
            self.disclosures
                .iter()
                .rev()
                .find(|d| d.rect.contains(x, document_y))
                .map(|d| PageAction::Disclosure(d.key))
        })
    }
    /// Nearest visible text caret for document-space coordinates.
    pub fn text_position(&self, x: i32, document_y: i32) -> Option<crate::TextPoint> {
        text_selection::point(self, x, document_y)
    }
    /// Copyable local text plus document-space highlight rectangles. Endpoints
    /// must come from this same layout, not a document before reflow.
    pub fn select_text(
        &self,
        anchor: crate::TextPoint,
        focus: crate::TextPoint,
    ) -> Option<crate::TextSelection> {
        text_selection::select(self, anchor, focus)
    }
    /// One Unicode word segment under painted text. Blank page areas never select a neighbour.
    pub fn word_at(&self, x: i32, document_y: i32) -> Option<crate::TextSelection> {
        crate::text_word::at(self, x, document_y)
    }
    /// All selectable text laid out in this document, including below the fold.
    /// No browser chrome or clipboard interaction occurs here.
    pub fn select_all_text(&self) -> Option<crate::TextSelection> {
        text_selection::all(self)
    }
    /// Links in reading/focus order. Distinct anchors to the same destination
    /// retain distinct entries, wrapping does not create extra tab stops.
    pub fn keyboard_links(&self) -> &[LinkTarget] {
        &self.keyboard_links
    }
    fn add_link(&mut self, r: Rect, id: Id, href: String) {
        if let Some(&slot) = self.link_id_to_index.get(&id) {
            self.keyboard_links[slot].rects.push(r);
        } else {
            self.link_id_to_index.insert(id, self.keyboard_links.len());
            self.keyboard_links.push(LinkTarget {
                id,
                href: href.clone(),
                rects: vec![r],
                accessible_name: None,
            });
        }
        self.links.push((r, href));
    }
    pub fn ops(&self) -> &[Op] {
        &self.ops
    }
    pub fn anchor(&self, fragment: &str) -> Option<i32> {
        if fragment.is_empty() || fragment.eq_ignore_ascii_case("top") {
            return Some(0);
        }
        self.anchors.get(fragment).copied()
    }
    /// Find a bounded number of matches among laid-out, visible text; returns document-relative rectangles.
    pub fn find(&self, query: &str, limit: usize) -> Vec<crate::TextMatch> {
        crate::find::matches(self, query, limit)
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
    // All uses on this line share the exact same measured advance, including
    // words skipped by the bounded cache or larger than its per-word limit.
    Word(String, Style, Id, i32),
    Image(Arc<Image>, i32, i32, Id, i32),
    Choice(ChoiceControl, i32),
}
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LayoutFailure {
    Superseded,
    BudgetExceeded,
}
pub const WEB_LAYOUT_LIMIT_WARNING: &str = "This article exceeds Katakage's layout limits.";

const MAX_WEB_LAYOUT_STEPS: u32 = 150_000;
const MAX_WEB_LAYOUT_TEXT_RUN: usize = 32768;
#[derive(Default)]
struct LayoutBudget {
    steps: std::cell::Cell<u32>,
    exceeded: std::cell::Cell<bool>,
}
#[derive(Default)]
struct Measurements<'a>(
    std::cell::RefCell<MeasuredWidths>,
    Option<&'a AtomicBool>,
    Option<LayoutBudget>,
);
#[derive(Default)]
struct MeasuredWidths {
    slots: HashMap<(crate::font::Typeface, i32), HashMap<String, i32>>,
    entries: usize,
    bytes: usize,
}
impl Measurements<'_> {
    fn failure(&self) -> Option<LayoutFailure> {
        if self.1.is_some_and(|stop| stop.load(Ordering::Acquire)) {
            Some(LayoutFailure::Superseded)
        } else if self.2.as_ref().is_some_and(|budget| budget.exceeded.get()) {
            Some(LayoutFailure::BudgetExceeded)
        } else {
            None
        }
    }
    fn stopped(&self) -> bool {
        self.failure().is_some()
    }
    fn step(&self) -> bool {
        self.spend(1)
    }
    fn spend(&self, requested: u32) -> bool {
        if self.stopped() {
            return false;
        }
        if let Some(b) = &self.2 {
            let count = b.steps.get().saturating_add(requested);
            if count > MAX_WEB_LAYOUT_STEPS {
                b.exceeded.set(true);
                return false;
            }
            b.steps.set(count);
        }
        true
    }
    fn text_run(&self, bytes: usize) -> bool {
        if let Some(b) = &self.2 {
            if bytes > MAX_WEB_LAYOUT_TEXT_RUN {
                b.exceeded.set(true);
                return false;
            }
        }
        !self.stopped()
    }
    /// Cache widths only within this layout invocation. No cross-document text
    /// storage, and no caching of long or cheap atlas-only runs.
    fn get(&self, face: crate::font::Typeface, text: &str, size: i32) -> i32 {
        if text.len() > 192 || !face.shaped(text) {
            return face.measure(text, size);
        }
        let mut m = self.0.borrow_mut();
        let k = (face, size);
        if let Some(&v) = m.slots.get(&k).and_then(|b| b.get(text)) {
            return v;
        }
        let width = face.measure(text, size);
        if m.entries < 768 && m.bytes + text.len() <= 32768 {
            m.bytes += text.len();
            m.entries += 1;
            m.slots.entry(k).or_default().insert(text.to_owned(), width);
        }
        width
    }
}
#[cfg(test)]
mod measured_width_tests {
    use super::*;
    use crate::font::Typeface;
    #[test]
    fn exact_run_metrics_stay_bounded_and_do_not_mix_faces_or_sizes() {
        let c = Measurements::default();
        for font in Typeface::ALL {
            for size in [11, 18, 33] {
                for sample in ["日本語", "WiFi", "مرحبا", "Café", " "] {
                    let direct = font.measure(sample, size);
                    assert_eq!(c.get(font, sample, size), direct);
                    assert_eq!(c.get(font, sample, size), direct);
                }
            }
        }
        let n = c.0.borrow().entries;
        let long = "日本語".repeat(60);
        let _ = c.get(Typeface::DEFAULT, &long, 18);
        assert_eq!(c.0.borrow().entries, n);
        for i in 0..1000 {
            let text = format!("élève-{i}");
            let measured = c.get(Typeface::DEFAULT, &text, 18);
            assert_eq!(measured, Typeface::DEFAULT.measure(&text, 18));
        }
        let inner = c.0.borrow();
        assert!(inner.entries <= 768 && inner.bytes <= 32768);
    }
}
struct Flow<'m> {
    metrics: &'m Measurements<'m>,
    left: i32,
    width: i32,
    definite_height: Option<i32>,
    x: i32,
    y: i32,
    items: Vec<(i32, Item, Option<(Id, String)>, Join)>,
    paragraph: Id,
    hard_break: bool,
    ascent: i32,
    descent: i32,
    space: bool,
    align: Align,
    dir: Direction,
}
impl<'m> Flow<'m> {
    fn new(metrics: &'m Measurements<'m>, left: i32, y: i32, width: i32, paragraph: Id) -> Self {
        Self {
            metrics,
            left,
            width: width.max(1),
            definite_height: None,
            x: 0,
            y,
            items: vec![],
            paragraph,
            hard_break: false,
            ascent: 0,
            descent: 0,
            space: false,
            align: Align::Start,
            dir: Direction::Ltr,
        }
    }
    fn flush(&mut self, sc: &mut Scene) {
        if self.metrics.stopped() {
            return;
        }
        let rtl = self.bidi_positions();
        let remaining = (self.width - self.x).max(0);
        let offset = match self.align {
            Align::Left => 0,
            Align::Right => remaining,
            Align::Center => remaining / 2,
            Align::Start => {
                if rtl {
                    remaining
                } else {
                    0
                }
            }
            Align::End => {
                if rtl {
                    0
                } else {
                    remaining
                }
            }
        };
        for (x, i, link, join) in self.items.drain(..) {
            let x = x + self.left + offset;
            let (op, r) = match i {
                Item::Word(t, s, owner, width) => {
                    sc.text_fragments.push(Fragment {
                        op: sc.ops.len(),
                        paragraph: self.paragraph,
                        owner,
                        join,
                    });
                    let baseline = self.y + self.ascent - s.baseline_rise;
                    let r = Rect {
                        x,
                        y: baseline - s.font,
                        w: width,
                        h: s.font + s.font / 3,
                    };
                    (
                        Op::Text {
                            rect: r,
                            baseline,
                            text: t,
                            style: s,
                        },
                        r,
                    )
                }
                Item::Image(im, w, h, owner, rise) => {
                    let r = Rect {
                        x,
                        y: self.y + self.ascent - h - rise,
                        w,
                        h,
                    };
                    sc.image_fragments.push((sc.ops.len(), owner, r));
                    (Op::Image(r, im), r)
                }
                Item::Choice(mut control, size) => {
                    let r = Rect {
                        x,
                        y: self.y + self.ascent - size,
                        w: size,
                        h: size,
                    };
                    control.rect = r;
                    let radio = control.kind == ChoiceKind::Radio;
                    let (fill, stroke) = if control.checked {
                        (Color(137, 44, 84), Color(111, 39, 72))
                    } else {
                        (Color(249, 246, 245), Color(109, 92, 103))
                    };
                    let alpha = if control.disabled { 115 } else { 255 };
                    let frame = Op::Frame {
                        rect: r,
                        fill: Some(fill),
                        fill_alpha: alpha,
                        stroke: Some(stroke),
                        stroke_alpha: alpha,
                        thickness: 1,
                        radius: if radio { size / 2 } else { (size / 5).max(1) },
                    };
                    let checked = control.checked;
                    sc.choices.push(control);
                    if !checked || size < 8 {
                        (frame, r)
                    } else {
                        sc.ops.push(frame);
                        if radio {
                            let dot = size / 2;
                            let mark = Rect {
                                x: r.x + (size - dot) / 2,
                                y: r.y + (size - dot) / 2,
                                w: dot,
                                h: dot,
                            };
                            (
                                Op::Frame {
                                    rect: mark,
                                    fill: Some(Color(255, 255, 255)),
                                    fill_alpha: alpha,
                                    stroke: None,
                                    stroke_alpha: 0,
                                    thickness: 0,
                                    radius: dot / 2,
                                },
                                r,
                            )
                        } else {
                            (Op::Checkmark(r, Color(255, 255, 255), alpha), r)
                        }
                    }
                }
            };
            sc.ops.push(op);
            if let Some((id, href)) = link {
                sc.add_link(r, id, href)
            }
        }
        self.y += self.ascent + self.descent;
        self.x = 0;
        self.ascent = 0;
        self.descent = 0;
        self.space = false
    }
    fn bidi_positions(&mut self) -> bool {
        if self.dir == Direction::Ltr
            && !self
                .items
                .iter()
                .any(|(_, i, _, _)| matches!(i,Item::Word(s,_,_,_) if !s.is_ascii()))
        {
            return false;
        }
        let mut combining = String::new();
        let mut cells = vec![];
        let mut starts = vec![];
        let mut last = 0i32;
        for (i, (x, item, _, _)) in self.items.iter().enumerate() {
            if *x > last {
                starts.push(combining.len());
                combining.push(' ');
                cells.push((None, *x - last));
            }
            starts.push(combining.len());
            let w = match item {
                Item::Word(t, _, _, width) => {
                    combining.push_str(t);
                    *width
                }
                Item::Image(_, w, _, _, _) => {
                    combining.push('\u{fffc}');
                    *w
                }

                Item::Choice(_, size) => {
                    combining.push('\u{fffc}');
                    *size
                }
            };
            cells.push((Some(i), w));
            last = *x + w;
        }
        let (rtl, order) = bidi::visual_order(&combining, &starts, self.dir);
        let mut x = 0;
        for i in order {
            let (item, width) = cells[i];
            if let Some(item) = item {
                self.items[item].0 = x;
            }
            x += width;
        }
        rtl
    }
    fn add(&mut self, item: Item, link: Option<(Id, &str)>, sc: &mut Scene) {
        if !self.metrics.step() {
            return;
        }
        let (w, a, d, space) = match &item {
            Item::Word(_, s, _, width) => {
                let leading = s.leading.for_font(s.font);
                (
                    *width,
                    (s.font + s.baseline_rise).max(0),
                    (leading - s.font - s.baseline_rise).max(0),
                    self.metrics.get(s.typeface(), " ", s.font),
                )
            }
            Item::Image(_, w, h, _, rise) => (*w, (*h + *rise).max(0), (-*rise).max(0), 4),
            Item::Choice(_, size) => (*size, *size, 0, 4),
        };
        let join = if self.hard_break {
            Join::Line
        } else if self.space {
            Join::Space
        } else {
            Join::Tight
        };
        let mut gap = if self.space && self.x > 0 { space } else { 0 };
        // An inline checkbox needs breathing room beside its accompanying text even
        // when there is no literal source whitespace. This is layout, not a glyph:
        // do not insert a text character, pad the hit box or double an existing space.
        let previous = self.items.last().map(|(_, i, _, _)| i);
        let check_text = match (previous, &item) {
            (Some(Item::Choice(c, _)), Item::Word(..))
            | (Some(Item::Word(..)), Item::Choice(c, _)) => c.kind == ChoiceKind::Checkbox,
            _ => false,
        };
        if check_text {
            gap = gap.max(6);
        }

        let wrap = match &item {
            Item::Word(_, s, _, _) => {
                matches!(s.whitespace, WhiteSpace::Normal | WhiteSpace::PreWrap)
            }
            _ => true,
        };
        if wrap && self.x > 0 && self.x + gap + w > self.width {
            self.flush(sc);
            gap = 0
        }
        self.x += gap;
        self.items.push((
            self.x,
            item,
            link.map(|(id, href)| (id, href.to_owned())),
            join,
        ));
        self.x += w;
        self.ascent = self.ascent.max(a);
        self.descent = self.descent.max(d);
        self.hard_break = false;
        self.space = false;
    }
    fn add_word(
        &mut self,
        text: String,
        style: &Style,
        owner: Id,
        link: Option<(Id, &str)>,
        sc: &mut Scene,
    ) {
        let w = self.metrics.get(style.typeface(), &text, style.font);
        self.add(Item::Word(text, style.clone(), owner, w), link, sc);
    }
    /// Keep a full font-shaping run for each line, but use Unicode break
    /// boundaries inside a CJK-containing token. In particular punctuation can
    /// stay with its preceding character and a prior Latin word need not leave
    /// the rest of the line empty.
    fn wrap_cjk(
        &mut self,
        text: &str,
        style: &Style,
        owner: Id,
        link: Option<(Id, &str)>,
        sc: &mut Scene,
    ) {
        let face = style.typeface();
        let gap = if self.space && self.x > 0 {
            self.metrics.get(face, " ", style.font)
        } else {
            0
        };
        let mut available = self.width - self.x - gap;
        let mut start = 0;
        let mut last = 0;
        let mut advance = 0i32;
        for (next, _) in unicode_linebreak::linebreaks(text) {
            if self.metrics.stopped() {
                return;
            }
            let piece = &text[last..next];
            let used = self.metrics.get(face, piece, style.font);
            if advance.saturating_add(used) > available {
                if start < last {
                    self.add_word(text[start..last].into(), style, owner, link, sc);
                    self.flush(sc);
                    start = last;
                } else if self.x > 0 {
                    let before_space = self.space;
                    self.flush(sc);
                    self.space = before_space;
                }
                advance = 0;
                available = self.width;
                if used > available {
                    // A tiny viewport or an unusually long unbreakable segment:
                    // retain the existing emergency grapheme wrap.
                    self.word_fallback(piece, used, style, owner, link, sc);
                    if next < text.len() {
                        self.flush(sc);
                    }
                    start = next;
                    last = next;
                    continue;
                }
            }
            advance = advance.saturating_add(used);
            last = next;
        }
        if start < text.len() {
            self.add_word(text[start..].into(), style, owner, link, sc);
        }
    }

    fn word(&mut self, t: &str, s: &Style, owner: Id, link: Option<(Id, &str)>, sc: &mut Scene) {
        if t.is_empty() || !self.metrics.text_run(t.len()) {
            return;
        }
        let width = self.metrics.get(s.typeface(), t, s.font);
        let remaining = self.width
            - self.x
            - if self.space && self.x > 0 {
                self.metrics.get(s.typeface(), " ", s.font)
            } else {
                0
            };
        if !matches!(s.whitespace, WhiteSpace::Pre | WhiteSpace::NoWrap)
            && !t.is_ascii()
            && crate::font_fallback::contains_cjk(t)
            && width > remaining
        {
            self.wrap_cjk(t, s, owner, link, sc);
        } else {
            self.word_fallback(t, width, s, owner, link, sc);
        }
    }
    fn word_fallback(
        &mut self,
        t: &str,
        word_width: i32,
        s: &Style,
        owner: Id,
        link: Option<(Id, &str)>,
        sc: &mut Scene,
    ) {
        if matches!(s.whitespace, WhiteSpace::Pre | WhiteSpace::NoWrap) || word_width <= self.width
        {
            self.add(Item::Word(t.into(), s.clone(), owner, word_width), link, sc);
            return;
        }
        if self.x > 0 {
            let separated = self.space;
            self.flush(sc);
            self.space = separated;
        }
        let mut part = String::new();
        let mut width = 0;
        for cluster in t.graphemes(true) {
            if self.metrics.stopped() {
                return;
            }
            let adv = self.metrics.get(s.typeface(), cluster, s.font);
            if width + adv > self.width && !part.is_empty() {
                self.add_word(std::mem::take(&mut part), s, owner, link, sc);
                self.flush(sc);
                width = 0
            }
            part.push_str(cluster);
            width += adv
        }
        if !part.is_empty() {
            self.add_word(part, s, owner, link, sc)
        }
    }
    fn text(&mut self, t: &str, s: &Style, owner: Id, link: Option<(Id, &str)>, sc: &mut Scene) {
        if matches!(s.whitespace, WhiteSpace::Pre | WhiteSpace::PreWrap) {
            let expanded = t.replace('\t', "    ");
            let mut rows = expanded.split('\n').peekable();
            while let Some(row) = rows.next() {
                if self.metrics.stopped() {
                    return;
                }
                if s.whitespace == WhiteSpace::Pre {
                    self.word(row, s, owner, link, sc);
                } else {
                    for run in row.split_inclusive(' ') {
                        self.word(run, s, owner, link, sc);
                    }
                }
                if rows.peek().is_some() {
                    if self.items.is_empty() {
                        self.y += s.leading.for_font(s.font)
                    } else {
                        self.flush(sc)
                    }
                    self.hard_break = true;
                }
            }
            return;
        }
        let mut start = 0;
        for (i, c) in t.char_indices() {
            if i & 255 == 0 && self.metrics.stopped() {
                return;
            }
            if c.is_ascii_whitespace() {
                self.word(&t[start..i], s, owner, link, sc);
                self.space = true;
                start = i + c.len_utf8()
            }
        }
        self.word(&t[start..], s, owner, link, sc)
    }
}
struct Builder<'a> {
    d: &'a Document,
    sheet: Sheet,
    sc: Scene,
    assets: &'a Assets,
    page: u64,
    open: &'a HashMap<Id, bool>,
    choices: &'a controls::Book,
    viewport_height: Option<i32>,
    density: f32,
    overflow_bottom: i32,
}
impl Builder<'_> {
    fn node(&mut self, id: Id, ps: &Style, link: Option<(Id, &str)>, f: &mut Flow) {
        self.node_forced(id, ps, link, f, None)
    }
    fn node_forced(
        &mut self,
        id: Id,
        ps: &Style,
        link: Option<(Id, &str)>,
        f: &mut Flow,
        forced: Option<i32>,
    ) {
        if !f.metrics.step() {
            return;
        }
        let n = &self.d.nodes[id];
        if let Kind::Text(t) = &n.kind {
            f.text(t, ps, id, link, &mut self.sc);
            return;
        }
        let mut s = self.sheet.style(self.d, id, ps);
        if s.display == Display::None {
            return;
        }
        if matches!(n.tag(), "html" | "body") && self.sc.canvas.is_none() {
            if let Some(c) = s.bg {
                let v = |p: u8| {
                    ((u32::from(p) * u32::from(s.bg_alpha)
                        + 255 * u32::from(255 - s.bg_alpha)
                        + 127)
                        / 255) as u8
                };
                self.sc.canvas = Some(Color(v(c.0), v(c.1), v(c.2)));
                if s.bg_alpha != 255 {
                    // The root background propagates to the canvas. Painting a
                    // second translucent box over it would darken it twice.
                    s.bg = None;
                }
            }
        }
        let details = n.tag() == "details";
        // Closed/open semantics must not disappear if author CSS changes display.
        // This subset lays out the actual disclosure as a block.
        if details {
            s.display = Display::Block;
        }
        let href = if n.tag() == "a" {
            n.attr("href").map(|href| (id, href)).or(link)
        } else {
            link
        };
        if n.tag() == "br" {
            if f.items.is_empty() {
                f.y += s.font + s.font / 3
            } else {
                f.flush(&mut self.sc)
            }
            f.hard_break = true;
            return;
        }
        if let Some(c) = self.choices.get(id) {
            let bounds = Rect {
                x: 0,
                y: 0,
                w: 0,
                h: 0,
            };
            let info = ChoiceControl {
                key: ChoiceKey {
                    page: self.page,
                    node: id,
                },
                kind: c.kind,
                checked: c.checked,
                disabled: c.disabled,
                rect: bounds,
                label: None,
            };
            let size = s.font.clamp(13, 23).min(f.width).max(1);
            f.add(Item::Choice(info, size), None, &mut self.sc);
            return;
        }
        if n.tag() == "img" {
            self.sc.has_responsive_images |= n.attr("srcset").is_some()
                || n.parent.is_some_and(|p| self.d.nodes[p].tag() == "picture");
            let selected = crate::responsive_image::for_image(
                self.d,
                id,
                self.sc.width,
                self.viewport_height,
                self.density,
                self.assets.is_web(),
            );
            let chosen_src = selected.path;
            let mut image_density = selected.density;
            let im = self.assets.image(chosen_src).or_else(|| {
                // A selected srcset candidate may be unavailable or outside
                // the authorized in-memory web inventory. Keep the ordinary
                // img source as a graceful fallback rather than hiding a
                // valid image. The asset provider never widens its authority.
                if !self.assets.is_web() {
                    return None; // Preserve the local viewer's failed-selection rule.
                }
                let fallback = n.attr("src")?.trim();
                if fallback.is_empty() || fallback == chosen_src.trim() {
                    return None;
                }
                let recovered = self.assets.image(fallback)?;
                image_density = 1.;
                Some(recovered)
            });
            if let Some(im) = im {
                let desired = n
                    .attr("width")
                    .and_then(|a| a.parse().ok())
                    .unwrap_or_else(|| {
                        (im.width as f32 / image_density).round().clamp(1., 2048.) as i32
                    });
                let want = s.box_model.image_width(f.width, s.font, desired);
                let raw_h = n
                    .attr("height")
                    .and_then(|a| a.parse::<i32>().ok())
                    .unwrap_or((im.height as i32 * want / im.width as i32).max(1))
                    .clamp(1, 2048);
                let req_h = s
                    .box_model
                    .vertical(f.definite_height, self.viewport_height, s.font, 0)
                    .outer_height(raw_h)
                    .clamp(1, 2048);
                let w = want.min(f.width);
                let h = (req_h * w / want).max(1);
                f.add(
                    Item::Image(im, w, h, id, s.baseline_rise),
                    href,
                    &mut self.sc,
                );
            } else {
                self.sc
                    .warnings
                    .push(format!("Unavailable image: {chosen_src}"));
                f.text(
                    n.attr("alt").unwrap_or("[image]"),
                    &s,
                    id,
                    href,
                    &mut self.sc,
                )
            }
            return;
        }
        if matches!(
            s.display,
            Display::Block | Display::Flex | Display::Table | Display::Grid
        ) || forced.is_some()
        {
            if let Some(w) = forced {
                s.box_model.width = Some(Length::Px(w * 1000));
                s.box_model.border_box = true;
                s.box_model.margin[1] = Margin::ZERO;
                s.box_model.margin[3] = Margin::ZERO;
                s.box_model.min = None;
                s.box_model.max = None;
            }

            f.flush(&mut self.sc);
            let used = s.box_model.block(f.width, s.font);
            let width = used.outer_w;
            let vertical = s.box_model.vertical(
                f.definite_height,
                self.viewport_height,
                s.font,
                used.pad[0] + used.pad[2],
            );
            let x = f.left + used.margin_l;
            let y = f.y + used.margin_t;
            if let Some(anchor) = n.attr("id").filter(|s| !s.is_empty()) {
                self.sc.anchors.entry(anchor.to_string()).or_insert(y);
            }
            let ix = self.sc.ops.len();
            let stroke = s
                .stroke_color
                .unwrap_or(Some(s.color))
                .filter(|_| used.stroke > 0);
            let placeholder = Rect {
                x,
                y,
                w: width,
                h: 0,
            };
            let decorative = stroke.is_some() || s.radius != Length::ZERO;
            if decorative && (s.bg.is_some() || stroke.is_some()) {
                self.sc.ops.push(Op::Frame {
                    rect: placeholder,
                    fill: s.bg,
                    fill_alpha: s.bg_alpha,
                    stroke,
                    stroke_alpha: s.stroke_color.map_or(s.ink_alpha, |_| s.stroke_alpha),
                    thickness: used.stroke,
                    radius: 0,
                });
            } else if let Some(c) = s.bg {
                self.sc.ops.push(if s.bg_alpha == 255 {
                    Op::Rect(placeholder, c)
                } else {
                    Op::Translucent(placeholder, c, s.bg_alpha)
                });
            }
            let has_box = self.sc.ops.len() > ix;
            let mut b = Flow::new(
                f.metrics,
                x + used.pad[3],
                y + used.pad[0],
                width - used.pad[3] - used.pad[1],
                id,
            );
            b.align = s.align;
            b.dir = s.dir;
            b.definite_height = vertical.definite_content_height().or_else(|| {
                if n.tag() == "#document" {
                    self.viewport_height
                } else {
                    None
                }
            });
            if s.display == Display::Flex {
                self.flex_children(id, &s, href, &mut b);
            } else if s.display == Display::Grid {
                self.grid_children(id, &s, href, &mut b);
            } else if s.display == Display::Table {
                self.table_children(id, &s, href, &mut b);
            } else if n.tag() == "details" {
                self.disclosure_children(id, &s, href, &mut b);
            } else if matches!(n.tag(), "ul" | "ol") {
                self.list_children(id, &s, href, &mut b);
            } else {
                for &child in &n.children {
                    self.node(child, &s, href, &mut b);
                }
            }
            b.flush(&mut self.sc);
            let natural = b.y + used.pad[2] - y;
            let h = vertical.outer_height(natural);
            if natural > h {
                self.overflow_bottom = self.overflow_bottom.max(b.y + used.pad[2]);
            }
            if has_box {
                match &mut self.sc.ops[ix] {
                    Op::Rect(rect, _) | Op::Translucent(rect, _, _) => rect.h = h,
                    Op::Frame { rect, radius, .. } => {
                        rect.h = h;
                        *radius = s.radius.resolve(width.min(h), s.font);
                    }
                    _ => unreachable!("placeholder box"),
                }
            }
            f.y = y + h + used.margin_b;
        } else {
            for &child in &n.children {
                self.node(child, &s, href, f)
            }
        }
    }
    fn disclosure_children(
        &mut self,
        id: Id,
        style: &Style,
        link: Option<(Id, &str)>,
        flow: &mut Flow,
    ) {
        let n = &self.d.nodes[id];
        let open = self
            .open
            .get(&id)
            .copied()
            .unwrap_or_else(|| n.attr("open").is_some());
        let title = n
            .children
            .iter()
            .copied()
            .find(|&c| self.d.nodes[c].tag() == "summary");
        let text_style =
            title.map_or_else(|| style.clone(), |t| self.sheet.style(self.d, t, style));
        if text_style.display != Display::None {
            let at = flow.y;
            let inset = (text_style.font + 8).min(flow.width.saturating_sub(1));
            let rtl = style.dir == Direction::Rtl;
            let left = if rtl { flow.left } else { flow.left + inset };
            let mut line = Flow::new(
                flow.metrics,
                left,
                at,
                flow.width - inset,
                title.unwrap_or(id),
            );
            line.align = style.align;
            line.dir = style.dir;
            let start = self.sc.text_fragments.len();
            if let Some(summary) = title {
                self.node(summary, style, link, &mut line);
            } else {
                line.text("Details", &text_style, id, link, &mut self.sc);
            }
            line.flush(&mut self.sc);
            flow.y = line
                .y
                .max(at + text_style.leading.for_font(text_style.font));
            let mut label = String::new();
            for f in &self.sc.text_fragments[start..] {
                let Op::Text { text, .. } = &self.sc.ops[f.op] else {
                    continue;
                };
                if !label.is_empty() && f.join != Join::Tight {
                    label.push(' ');
                }
                label.push_str(text);
                if label.len() >= 256 {
                    break;
                }
            }
            let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
            let label = if label.is_empty() {
                "Details".into()
            } else {
                label.chars().take(128).collect()
            };
            self.sc.disclosures.push(Disclosure {
                key: DisclosureKey {
                    page: self.page,
                    node: id,
                },
                rect: Rect {
                    x: flow.left,
                    y: at,
                    w: flow.width,
                    h: flow.y - at,
                },
                label,
                open,
            });
            let marker = if open {
                "▾"
            } else if rtl {
                "◂"
            } else {
                "▸"
            };
            let w = text_style.typeface().measure(marker, text_style.font);
            if w <= inset {
                let baseline = at + text_style.font;
                let x = if rtl {
                    flow.left + flow.width - w - 3
                } else {
                    flow.left + 3
                };
                self.sc.ops.push(Op::Text {
                    rect: Rect {
                        x,
                        y: at,
                        w,
                        h: text_style.font,
                    },
                    baseline,
                    text: marker.into(),
                    style: text_style,
                });
            }
        }
        if open {
            for &child in &n.children {
                if Some(child) != title {
                    self.node(child, style, link, flow);
                }
            }
        }
    }
    fn list_children(&mut self, id: Id, style: &Style, link: Option<(Id, &str)>, flow: &mut Flow) {
        let n = &self.d.nodes[id];
        let reverse = n.attr("reversed").is_some();
        let stride = if reverse { -1i64 } else { 1 };
        let count = n
            .children
            .iter()
            .filter(|&&c| self.d.nodes[c].tag() == "li")
            .count() as i64;
        let mut next = n
            .attr("start")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(if reverse { count } else { 1 })
            .clamp(-999_999, 999_999);
        for &c in &n.children {
            let item = &self.d.nodes[c];
            if item.tag() != "li" {
                if !matches!(&item.kind,Kind::Text(s) if s.trim().is_empty()) {
                    self.node(c, style, link, flow);
                }
                continue;
            }
            if let Some(value) = item.attr("value").and_then(|v| v.parse::<i64>().ok()) {
                next = value.clamp(-999_999, 999_999)
            }
            let computed = self.sheet.style(self.d, c, style);
            if computed.display == Display::None {
                continue;
            }
            let marker = match computed.marker {
                Marker::None => String::new(),
                Marker::Disc => "•".to_string(),
                Marker::Decimal => format!("{next}."),
            };
            next = (next + stride).clamp(-999_999, 999_999);
            let mark_w = computed.typeface().measure(&marker, computed.font);
            let inset = if marker.is_empty() {
                0
            } else {
                (mark_w + computed.font)
                    .max(computed.font * 2)
                    .min(flow.width - 1)
            };
            let rtl = computed.dir == Direction::Rtl;
            let x = if rtl { flow.left } else { flow.left + inset };
            let mut item_flow = Flow::new(flow.metrics, x, flow.y, flow.width - inset, c);
            item_flow.align = computed.align;
            item_flow.dir = computed.dir;
            let first = self.sc.ops.len();
            self.node(c, style, link, &mut item_flow);
            item_flow.flush(&mut self.sc);
            if !marker.is_empty() {
                let baseline = self.sc.ops[first..]
                    .iter()
                    .find_map(|op| {
                        if let Op::Text { baseline, .. } = op {
                            Some(*baseline)
                        } else {
                            None
                        }
                    })
                    .unwrap_or(flow.y + computed.font);
                let x = if rtl {
                    flow.left + flow.width - inset + computed.font / 2
                } else {
                    (flow.left + inset - mark_w - computed.font / 2).max(flow.left)
                };
                let rect = Rect {
                    x,
                    y: baseline - computed.font,
                    w: mark_w,
                    h: computed.font,
                };
                self.sc.ops.push(Op::Text {
                    rect,
                    baseline,
                    text: marker,
                    style: computed,
                });
                item_flow.y = item_flow.y.max(baseline + style.font / 3);
            }
            flow.y = item_flow.y;
        }
    }
    fn table_children(&mut self, id: Id, style: &Style, link: Option<(Id, &str)>, flow: &mut Flow) {
        use crate::table::{reserve_height, span_rows, Placement, MAX_COLUMNS};
        let mut rows = vec![];
        let mut captions = vec![];
        for &ch in &self.d.nodes[id].children {
            if !flow.metrics.step() {
                return;
            }
            let tag = self.d.nodes[ch].tag();
            if tag == "caption" {
                captions.push(ch);
            } else if tag == "tr" {
                let row = self.sheet.style(self.d, ch, style);
                if row.display != Display::None {
                    rows.push((id, ch, row));
                }
            } else if matches!(tag, "thead" | "tbody" | "tfoot") {
                let group = self.sheet.style(self.d, ch, style);
                if group.display == Display::None {
                    continue;
                }
                for &r in &self.d.nodes[ch].children {
                    if !flow.metrics.step() {
                        return;
                    }
                    if self.d.nodes[r].tag() == "tr" {
                        let row = self.sheet.style(self.d, r, &group);
                        if row.display != Display::None {
                            rows.push((ch, r, row));
                        }
                    }
                }
            }
        }
        for c in captions {
            self.node(c, style, link, flow);
        }
        if rows.is_empty() {
            for &child in &self.d.nodes[id].children {
                if self.d.nodes[child].tag() != "caption" {
                    self.node(child, style, link, flow);
                }
            }
            return;
        }

        // First pass only assigns slots. Row spans end at the visible row
        // group boundary and can never reserve more than the grid ceiling.
        let mut placement = Placement::default();
        let mut previous = None;
        let mut group_end = 0;
        let mut laid_rows = Vec::with_capacity(rows.len());
        for (i, (group, r, row)) in rows.iter().enumerate() {
            if !flow.metrics.step() {
                return;
            }
            let new_group = previous != Some(*group);
            if new_group {
                previous = Some(*group);
                group_end = i + rows[i..].iter().take_while(|(g, ..)| g == group).count();
            }
            placement.start_row(new_group);
            let mut cells = vec![];
            for &c in &self.d.nodes[*r].children {
                if !flow.metrics.step() {
                    return;
                }
                let n = &self.d.nodes[c];
                if !matches!(n.tag(), "td" | "th")
                    || self.sheet.style(self.d, c, row).display == Display::None
                {
                    continue;
                }
                let columns = n
                    .attr("colspan")
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, MAX_COLUMNS);
                let height = span_rows(n.attr("rowspan"), group_end - i);
                if let Some((x, width)) = placement.place(i, columns, height) {
                    cells.push((c, x, width, height));
                } else if columns == 1 {
                    break;
                }
            }
            laid_rows.push(cells);
        }
        let tracks = Tracks::new(
            placement.columns,
            flow.width,
            style.border_spacing.resolve(flow.width, style.font),
        );

        // Backgrounds live behind the entire grid. An opaque later row must
        // not cover text already laid through several rows by a spanning cell.
        let marks: Vec<_> = rows
            .iter()
            .map(|(_, _, row)| {
                row.bg.map(|ink| {
                    let at = self.sc.ops.len();
                    let rect = Rect {
                        x: flow.left,
                        y: 0,
                        w: flow.width,
                        h: 0,
                    };
                    self.sc.ops.push(if row.bg_alpha == 255 {
                        Op::Rect(rect, ink)
                    } else {
                        Op::Translucent(rect, ink, row.bg_alpha)
                    });
                    at
                })
            })
            .collect();

        let mut minimum = vec![0; rows.len()];
        let rtl = style.dir == Direction::Rtl;
        for (i, ((_, _, row), items)) in rows.into_iter().zip(laid_rows).enumerate() {
            if !flow.metrics.step() {
                return;
            }
            if i > 0 {
                flow.y += tracks.gap();
            }
            let top = flow.y;
            for (id, position, span, row_span) in items {
                if !flow.metrics.spend(row_span as u32) {
                    return;
                }
                let Some((offset, width)) = tracks.cell(position, span) else {
                    continue;
                };
                let x = if rtl {
                    flow.width - offset - width
                } else {
                    offset
                };
                let mut area = Flow::new(flow.metrics, flow.left + x, top, width, id);
                area.align = row.align;
                area.dir = row.dir;
                self.node_forced(id, &row, link, &mut area, Some(width));
                area.flush(&mut self.sc);
                reserve_height(&mut minimum[i..i + row_span], area.y - top, tracks.gap());
            }
            let bottom = top + minimum[i];
            if let Some(ix) = marks[i] {
                if let Op::Rect(rect, _) | Op::Translucent(rect, _, _) = &mut self.sc.ops[ix] {
                    rect.y = top;
                    rect.h = bottom - top;
                }
            }
            flow.y = bottom;
        }
    }
    fn grid_children(&mut self, id: Id, style: &Style, link: Option<(Id, &str)>, flow: &mut Flow) {
        let t = GridTracks::new(
            &style.grid.template,
            flow.width,
            style.font,
            style.grid.gap.resolve(flow.width, style.font),
        );
        let mut col = 0;
        let mut top = flow.y;
        let mut bottom = top;
        for &c in &self.d.nodes[id].children {
            let n = &self.d.nodes[c];
            let item = self.sheet.style(self.d, c, style);
            if item.display == Display::None
                || matches!(&n.kind,Kind::Text(s) if s.trim().is_empty())
            {
                continue;
            }
            let span = item.grid.span.min(t.len());
            if col + span > t.len() {
                top = bottom + t.gap;
                bottom = top;
                col = 0;
            }
            let (x, width) = t.area(col, span);
            let mut area = Flow::new(flow.metrics, flow.left + x, top, width, c);
            area.align = style.align;
            area.dir = style.dir;
            self.node_forced(c, style, link, &mut area, Some(width));
            area.flush(&mut self.sc);
            bottom = bottom.max(area.y);
            col += span;
        }
        flow.y = bottom;
    }
    fn flex_children(&mut self, id: Id, style: &Style, link: Option<(Id, &str)>, flow: &mut Flow) {
        let gap = style.flex.gap.resolve(flow.width, style.font);
        let mut kids = Vec::new();
        let mut measures = Vec::new();
        for &child in &self.d.nodes[id].children {
            let n = &self.d.nodes[child];
            let mut item = self.sheet.style(self.d, child, style);
            if item.display == Display::None
                || matches!(&n.kind,Kind::Text(s) if s.trim().is_empty())
            {
                continue;
            }
            let declared = item.flex.basis.or(item.box_model.width);
            if let Some(l) = declared {
                item.box_model.width = Some(l);
            } else {
                // Approximate shrink-to-fit before line layout; explicit flex-basis
                // is preferable for fixture cards.
                let text = self.d.text(child);
                let natural = style.typeface().measure(&text, style.font).max(1);
                item.box_model.width = Some(Length::Px(natural.min(4096) * 1000));
            }
            let basis = item.box_model.block(flow.width, style.font).outer_w;
            measures.push(Request {
                basis,
                grow: item.flex.grow,
                shrink: item.flex.shrink,
            });
            kids.push(child);
        }
        if style.flex.column {
            for (i, child) in kids.into_iter().enumerate() {
                if i > 0 {
                    flow.y += gap;
                }
                self.node_forced(child, style, link, flow, None);
                flow.flush(&mut self.sc);
            }
            return;
        }
        let rows = flex::rows(
            &measures,
            flow.width,
            gap,
            style.flex.wrap,
            style.flex.justify,
        );
        let mut next = 0;
        for (i, row) in rows.into_iter().enumerate() {
            if i > 0 {
                flow.y += gap;
            }
            let mut bottom = flow.y;
            for t in row {
                let mut area =
                    Flow::new(flow.metrics, flow.left + t.x, flow.y, t.width, kids[next]);
                area.align = style.align;
                area.dir = style.dir;
                self.node_forced(kids[next], style, link, &mut area, Some(t.width));
                area.flush(&mut self.sc);
                bottom = bottom.max(area.y);
                next += 1;
            }
            flow.y = bottom;
        }
    }
}
pub fn layout(d: &Document, width: i32, root: &Path, page: &Path) -> Scene {
    let assets = standalone_assets(root, page);
    layout_cached(
        d,
        width,
        None,
        1.,
        &assets,
        0,
        &HashMap::new(),
        &controls::Book::new(d),
    )
}
/// Layout with the CSS viewport height known, independent of physical DPI.
pub fn layout_viewport(d: &Document, width: i32, height: i32, root: &Path, page: &Path) -> Scene {
    layout_viewport_at_scale(d, width, height, 1., root, page)
}
/// Independent physical image density, measured against this CSS viewport.
pub fn layout_viewport_at_scale(
    d: &Document,
    width: i32,
    height: i32,
    density: f32,
    root: &Path,
    page: &Path,
) -> Scene {
    let assets = standalone_assets(root, page);
    layout_cached(
        d,
        width,
        Some(height),
        density,
        &assets,
        0,
        &HashMap::new(),
        &controls::Book::new(d),
    )
}
fn standalone_assets(root: &Path, page: &Path) -> Assets {
    // View already canonicalizes its root. Standalone callers can supply
    // ordinary paths: compare canonical-to-canonical at the asset boundary,
    // including the verbatim prefix returned by Windows.
    let normalized = root.canonicalize().unwrap_or_else(|_| root.to_owned());
    Assets::new(&normalized, page)
}
pub(crate) fn layout_cached(
    d: &Document,
    width: i32,
    height: Option<i32>,
    density: f32,
    assets: &Assets,
    page: u64,
    open: &HashMap<Id, bool>,
    choices: &controls::Book,
) -> Scene {
    layout_cancelable(d, width, height, density, assets, page, open, choices, None).unwrap_or_else(
        |_| {
            Scene::empty(
                width.clamp(1, 4096),
                vec![WEB_LAYOUT_LIMIT_WARNING.into()],
                true,
            )
        },
    )
}

pub(crate) fn layout_cancelable(
    d: &Document,
    width: i32,
    height: Option<i32>,
    density: f32,
    assets: &Assets,
    page: u64,
    open: &HashMap<Id, bool>,
    choices: &controls::Book,
    stop: Option<&AtomicBool>,
) -> Result<Scene, LayoutFailure> {
    let metrics = Measurements(
        Default::default(),
        stop,
        assets.is_web().then(LayoutBudget::default),
    );
    let check = || metrics.failure().map_or(Ok(()), Err);
    check()?;
    let width = width.clamp(1, 4096);
    let height = height.map(|h| h.clamp(1, 4096));
    let (sheet, warnings) = Sheet::document(d, assets, width, height);
    check()?;
    let mut b = Builder {
        d,
        sheet,
        sc: Scene::empty(width, warnings, false),
        assets,
        page,
        open,
        choices,
        viewport_height: height,
        density,
        overflow_bottom: 0,
    };
    let mut flow = Flow::new(&metrics, 0, 0, width, 0);
    b.node(0, &Style::default(), None, &mut flow);
    check()?;
    flow.flush(&mut b.sc);
    b.sc.height = flow.y.max(b.overflow_bottom);
    crate::semantics::build(d, choices, &mut b.sc);
    check()?;
    b.sc.link_id_to_index = HashMap::new();
    b.sc.bands = PaintBands::build(&b.sc.ops);
    check()?;
    Ok(b.sc)
}
