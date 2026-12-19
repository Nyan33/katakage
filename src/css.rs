//! An intentionally bounded CSS subset for static, local documents.
use crate::assets_cache::Assets;
use crate::bidi::Direction;
use crate::box_model::{self, BoxModel, Height, Length, Margin};
pub use crate::color::{Color, Rgba};
use crate::css_rules::{media_matches, strip_comments, Parts, Rules};
use crate::flex::{Flex, Justify};
use crate::font::{Family, Typeface};
use crate::grid::{self, Grid};
use crate::palette_vars::{self, Palette};
use crate::{
    dom::{Document, Id, Node},
    selector::{Selector, SelectorKey},
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Block,
    Grid,
    Table,
    Flex,
    Inline,
    None,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Align {
    #[default]
    Start,
    End,
    Left,
    Center,
    Right,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum WhiteSpace {
    #[default]
    Normal,
    NoWrap,
    Pre,
    PreWrap,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Leading {
    #[default]
    Normal,
    Px(i32),
    Unitless(i32),
}
impl Leading {
    pub(crate) fn for_font(self, font: i32) -> i32 {
        match self {
            Self::Normal => font * 4 / 3,
            Self::Px(px) => px,
            Self::Unitless(m) => (font * m + 500) / 1000,
        }
        .max(font)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Marker {
    #[default]
    None,
    Disc,
    Decimal,
}
#[derive(Clone, Debug)]
pub struct Style {
    palette: Palette,
    // Computed font pixel size of this local document's <html>, not of the application window.
    root_font: i32,
    pub display: Display,
    pub color: Color,
    pub(crate) ink_alpha: u8,
    pub bg: Option<Color>,
    pub(crate) bg_alpha: u8,
    pub font: i32,
    pub font_family: Family,
    pub font_weight: u16,
    pub(crate) leading: Leading,
    /// Effective rise over the shared inline baseline; positive lifts a glyph.
    pub(crate) baseline_rise: i32,
    pub(crate) align: Align,
    pub(crate) dir: Direction,
    pub(crate) whitespace: WhiteSpace,
    pub(crate) box_model: BoxModel,
    pub(crate) flex: Flex,
    pub(crate) grid: Grid,
    pub(crate) stroke_color: Option<Option<Color>>,
    pub(crate) stroke_alpha: u8,
    pub(crate) radius: Length,
    pub(crate) marker: Marker,
    pub(crate) border_spacing: Length,
    pub underline: bool,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            palette: Palette::default(),
            display: Display::Inline,
            color: Color(35, 34, 36),
            ink_alpha: 255,
            bg: None,
            bg_alpha: 255,
            font: 18,
            root_font: 18,
            font_family: Family::SansSerif,
            font_weight: 400,
            leading: Leading::Normal,
            baseline_rise: 0,
            align: Align::Start,
            dir: Direction::Ltr,
            whitespace: WhiteSpace::Normal,
            box_model: BoxModel::default(),
            flex: Flex::default(),
            grid: Grid::default(),
            stroke_color: None,
            stroke_alpha: 255,
            radius: Length::ZERO,
            marker: Marker::None,
            border_spacing: Length::Px(2000),
            underline: false,
        }
    }
}
impl Style {
    pub(crate) fn typeface(&self) -> Typeface {
        Typeface {
            family: self.font_family,
            bold: self.font_weight > 500,
        }
    }
}
#[derive(Clone, Debug)]
struct Declaration {
    key: String,
    value: String,
    important: bool,
}
#[derive(Debug)]
struct Rule {
    selector: Selector,
    decls: Arc<[Declaration]>,
    when: Arc<[Arc<str>]>,
}
#[derive(Debug, Default)]
pub struct Sheet {
    rules: Vec<Arc<Rule>>,
    index: RuleIndex,
}
#[derive(Debug, Default)]
struct RuleIndex {
    id: BTreeMap<String, Vec<usize>>,
    class: BTreeMap<String, Vec<usize>>,
    tag: BTreeMap<String, Vec<usize>>,
    other: Vec<usize>,
}
impl RuleIndex {
    fn insert(&mut self, n: usize, key: SelectorKey<'_>) {
        let bucket = match key {
            SelectorKey::Id(s) => self.id.entry(s.into()).or_default(),
            SelectorKey::Class(s) => self.class.entry(s.into()).or_default(),
            SelectorKey::Tag(s) => self.tag.entry(s.into()).or_default(),
            SelectorKey::Other => &mut self.other,
        };
        bucket.push(n);
    }
    fn candidates(&self, n: &Node) -> Vec<usize> {
        if n.tag().is_empty() || n.tag() == "#document" {
            return Vec::new();
        }
        let mut positions = self.other.clone();
        if let Some(bucket) = self.tag.get(n.tag()) {
            positions.extend_from_slice(bucket);
        }
        if let Some(bucket) = n.attr("id").and_then(|id| self.id.get(id)) {
            positions.extend_from_slice(bucket);
        }
        if let Some(classes) = n.attr("class").filter(|_| !self.class.is_empty()) {
            let mut seen = BTreeSet::new();
            for class in classes.split_ascii_whitespace() {
                if let Some(bucket) = self.class.get(class) {
                    if seen.insert(class) {
                        positions.extend_from_slice(bucket);
                    }
                }
            }
        }
        // Rules can be found through different buckets; preserve authored
        // source order exactly before cascade resolution. A rule has one key.
        positions.sort_unstable();
        positions
    }
}
#[derive(Debug)]
pub(crate) struct Program {
    bytes: usize,
    rules: Vec<Arc<Rule>>,
}
impl Program {
    pub(crate) fn compile(source: &str) -> Self {
        Self::compile_under(source, None)
    }
    fn compile_under(source: &str, media: Option<&str>) -> Self {
        let cleaned = strip_comments(source);
        let mut rules = vec![];
        let mut declarations = BTreeMap::new();
        fn add<'a>(
            source: &'a str,
            when: Arc<[Arc<str>]>,
            depth: usize,
            out: &mut Vec<Arc<Rule>>,
            declarations: &mut BTreeMap<&'a str, Arc<[Declaration]>>,
        ) {
            if depth > 16 {
                return;
            }
            for (head, body) in Rules::new(source) {
                if out.len() >= 4096 {
                    break;
                }
                if let Some(q) = head
                    .strip_prefix("@media")
                    .filter(|q| q.starts_with(char::is_whitespace) || q.starts_with('('))
                {
                    let mut children = when.to_vec();
                    children.push(Arc::from(q.trim()));
                    add(body, Arc::from(children), depth + 1, out, declarations);
                } else if !head.starts_with('@') {
                    let mut reusable = None;
                    for s in Parts::new(head, b',').take(64) {
                        if out.len() == 4096 {
                            break;
                        }
                        if let Some(selector) = Selector::parse(s) {
                            // Intern only exact repeated declarations during this
                            // one program compilation. Selectors, @media and
                            // authored order remain independent.
                            let block = reusable.get_or_insert_with(|| {
                                declarations
                                    .entry(body.trim())
                                    .or_insert_with(|| Arc::from(decls(body)))
                                    .clone()
                            });
                            out.push(Arc::new(Rule {
                                selector,
                                decls: block.clone(),
                                when: when.clone(),
                            }))
                        }
                    }
                }
            }
        }
        let context: Arc<[_]> = if let Some(q) = media {
            Arc::from([Arc::from(q)])
        } else {
            Arc::from([])
        };
        add(&cleaned, context, 0, &mut rules, &mut declarations);
        Self {
            bytes: source.len(),
            rules,
        }
    }
    pub(crate) fn compile_cascade(parts: &[crate::web_document::CssPiece]) -> Self {
        let Some((root, imported)) = parts.split_last() else {
            return Self::compile("");
        };
        // Raw imported CSS stays a separate syntax tree. A media condition
        // belongs to rule metadata, never to a text wrapper it can alter.
        let mut main = Self::compile_under(&root.source, root.media.as_deref());
        let mut start = Vec::new();
        let limit = 4096usize.saturating_sub(main.rules.len());
        let total = parts.iter().map(|p| p.source.len()).sum();
        for other in imported {
            let room = limit.saturating_sub(start.len());
            if room == 0 {
                break;
            }
            start.extend(
                Self::compile_under(&other.source, other.media.as_deref())
                    .rules
                    .into_iter()
                    .take(room),
            );
        }
        start.append(&mut main.rules);
        Self {
            bytes: total,
            rules: start,
        }
    }
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }
    fn apply_to(&self, width: i32, height: Option<i32>, sheet: &mut Sheet) {
        let mut prior = None::<&Arc<[Arc<str>]>>;
        let mut applies = true;
        for r in &self.rules {
            if prior.map_or(true, |p| !Arc::ptr_eq(p, &r.when)) {
                applies = r.when.iter().all(|q| media_matches(q, width, height));
                prior = Some(&r.when);
            }
            if applies {
                sheet.index.insert(sheet.rules.len(), r.selector.key());
                sheet.rules.push(r.clone());
            }
        }
    }
}
const MARGIN: [&str; 4] = ["margin-top", "margin-right", "margin-bottom", "margin-left"];
const PAD: [&str; 4] = [
    "padding-top",
    "padding-right",
    "padding-bottom",
    "padding-left",
];
const EDGE_PAIRS: [[&str; 2]; 4] = [
    ["margin-inline-start", "margin-inline-end"],
    ["margin-block-start", "margin-block-end"],
    ["padding-inline-start", "padding-inline-end"],
    ["padding-block-start", "padding-block-end"],
];

/// This engine currently lays out horizontal writing modes. Map author
/// logical edges to the same ranked longhands as physical declarations.
fn logical_key(key: &str, dir: Direction) -> &str {
    let (start, end) = if dir == Direction::Rtl {
        (1, 3)
    } else {
        (3, 1)
    };
    match key {
        "margin-inline-start" => MARGIN[start],
        "margin-inline-end" => MARGIN[end],
        "margin-block-start" => MARGIN[0],
        "margin-block-end" => MARGIN[2],
        "padding-inline-start" => PAD[start],
        "padding-inline-end" => PAD[end],
        "padding-block-start" => PAD[0],
        "padding-block-end" => PAD[2],
        "inline-size" => "width",
        "min-inline-size" => "min-width",
        "max-inline-size" => "max-width",
        "block-size" => "height",
        "min-block-size" => "min-height",
        "max-block-size" => "max-height",
        _ => key,
    }
}
fn declared_direction(value: &str, parent: Direction) -> Option<Direction> {
    match value.to_ascii_lowercase().as_str() {
        "rtl" => Some(Direction::Rtl),
        "ltr" | "initial" => Some(Direction::Ltr),
        "inherit" | "unset" => Some(parent),
        _ => None,
    }
}

fn component_words(v: &str) -> Vec<&str> {
    let mut start = 0;
    let mut nesting = 0u32;
    let mut words = vec![];
    for (i, c) in v.char_indices() {
        match c {
            '(' => nesting = nesting.saturating_add(1),
            ')' => nesting = nesting.saturating_sub(1),
            c if c.is_ascii_whitespace() && nesting == 0 => {
                if start < i {
                    words.push(&v[start..i]);
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < v.len() {
        words.push(&v[start..]);
    }
    words
}
fn decls(t: &str) -> Vec<Declaration> {
    let mut list = vec![];
    for raw in Parts::new(t, b';') {
        let Some((k, v)) = raw.split_once(':') else {
            continue;
        };
        let k = k.trim();
        let k = if k.starts_with("--") {
            k.to_owned()
        } else {
            k.to_ascii_lowercase()
        };
        let important = v
            .rsplit_once('!')
            .filter(|(_, end)| end.trim().eq_ignore_ascii_case("important"));
        let value = important.map_or(v, |(v, _)| v).trim();
        let mut push = |key: &str, val: &str| {
            list.push(Declaration {
                key: key.to_owned(),
                value: val.to_owned(),
                important: important.is_some(),
            })
        };
        match k.as_str() {
            "background" => push("background-color", value),
            "border" => {
                if value == "none" {
                    push("border-style", "none");
                    push("border-width", "3px");
                    push("border-color", "currentColor");
                    continue;
                }
                let mut width = None;
                let mut solid = false;
                let mut color = None;
                let mut valid = true;
                for token in component_words(value) {
                    if token == "solid" && !solid {
                        solid = true;
                    } else if width.is_none() && Length::parse(token).is_some() {
                        width = Some(token);
                    } else if color.is_none()
                        && (Rgba::parse(token).is_some()
                            || token.eq_ignore_ascii_case("currentColor"))
                    {
                        color = Some(token);
                    } else {
                        valid = false;
                        break;
                    }
                }
                if valid && solid {
                    push("border-style", "solid");
                    push("border-width", width.unwrap_or("3px"));
                    push("border-color", color.unwrap_or("currentColor"));
                }
            }
            "margin" => {
                if let Some(part) =
                    box_model::shorthand(value, MARGIN, |v| Margin::parse(v).is_some())
                {
                    for (k, v) in part {
                        push(k, v)
                    }
                }
            }
            "padding" => {
                if let Some(part) = box_model::shorthand(value, PAD, |v| Length::parse(v).is_some())
                {
                    for (k, v) in part {
                        push(k, v)
                    }
                }
            }
            "margin-inline" | "margin-block" | "padding-inline" | "padding-block" => {
                let pairs = match k.as_str() {
                    "margin-inline" => 0,
                    "margin-block" => 1,
                    "padding-inline" => 2,
                    _ => 3,
                };
                let pair = component_words(value);
                let valid = |v| {
                    if pairs < 2 {
                        Margin::parse(v).is_some()
                    } else {
                        Length::parse(v).is_some()
                    }
                };
                if let [a] | [a, _] = pair.as_slice() {
                    let b = pair.get(1).copied().unwrap_or(a);
                    if valid(a) && valid(b) {
                        push(EDGE_PAIRS[pairs][0], a);
                        push(EDGE_PAIRS[pairs][1], b);
                    }
                }
            }
            _ => push(&k, value),
        }
    }
    list
}
fn font_family(v: &str, inherited: Family) -> Option<Family> {
    if v.eq_ignore_ascii_case("inherit") || v.eq_ignore_ascii_case("unset") {
        return Some(inherited);
    }
    if v.eq_ignore_ascii_case("initial") {
        return Some(Family::SansSerif);
    }
    let mut first = None;
    for raw in Parts::new(v, b',') {
        let token = raw.trim();
        let lower = token.to_ascii_lowercase();
        let found = match lower.as_str() {
            "sans-serif" => Some(Family::SansSerif),
            "serif" => Some(Family::Serif),
            "monospace" => Some(Family::Monospace),
            _ => {
                if token.is_empty() {
                    return None;
                }
                let quote = token.as_bytes()[0];
                if matches!(quote, b'\'' | b'"') {
                    if token.len() < 3 || token.as_bytes().last() != Some(&quote) {
                        return None;
                    }
                } else if !token.split_ascii_whitespace().all(|word| {
                    let mut cs = word.chars();
                    cs.next().is_some_and(|c| {
                        !c.is_ascii() || c.is_ascii_alphabetic() || matches!(c, '-' | '_')
                    }) && cs.all(|c| {
                        !c.is_ascii() || c.is_ascii_alphanumeric() || matches!(c, '-' | '_')
                    })
                }) {
                    return None;
                }
                None // Named families are deliberately unavailable.
            }
        };
        first = first.or(found);
    }
    Some(first.unwrap_or_default())
}
#[derive(Clone, Copy)]
enum SpecifiedLeading {
    Computed(Leading),
    Element(Length),
    Root(Length),
}
impl SpecifiedLeading {
    fn parse(value: &str, parent: Leading) -> Option<Self> {
        match value {
            "normal" | "initial" => return Some(Self::Computed(Leading::Normal)),
            "inherit" | "unset" => return Some(Self::Computed(parent)),
            _ => {}
        }
        if let Some(q) = value.strip_suffix("rem") {
            return rem_factor(q).map(Self::Root);
        }
        if let Some(l) = Length::parse(value) {
            // Unitless zero is a <number>, not an inherited absolute length.
            if value != "0" {
                return Some(Self::Element(l));
            }
        }
        value
            .parse::<f32>()
            .ok()
            .filter(|x| x.is_finite() && (0.0..=32.0).contains(x))
            .map(|x| Self::Computed(Leading::Unitless((x * 1000.).round() as i32)))
    }
    fn compute(self, font: i32, root_font: i32) -> Leading {
        match self {
            Self::Computed(v) => v,
            Self::Element(l) => Leading::Px(l.resolve(font, font)),
            Self::Root(l) => Leading::Px(l.resolve(root_font, root_font)),
        }
    }
}
fn rem_factor(number: &str) -> Option<Length> {
    if number.is_empty() || number.chars().any(char::is_whitespace) {
        return None;
    }
    let factor = number.parse::<f32>().ok()?;
    (factor.is_finite() && (0.0..=4096.0).contains(&factor))
        .then(|| Length::Em((factor * 1000.).round() as i32))
}
fn apply(s: &mut Style, key: &str, v: &str, parent: &Style) -> bool {
    match key {
        "color" => {
            if let Some(c) = Rgba::parse(v) {
                s.color = c.color;
                s.ink_alpha = c.alpha;
            } else {
                return false;
            }
        }
        "background-color" => {
            if let Some(c) = Rgba::parse(v) {
                s.bg = (c.alpha > 0).then_some(c.color);
                s.bg_alpha = c.alpha;
            } else {
                return false;
            }
        }
        "display" => {
            s.display = match v {
                "block" => Display::Block,
                "flex" => Display::Flex,
                "grid" => Display::Grid,
                "table" => Display::Table,
                "inline" => Display::Inline,
                "none" => Display::None,
                _ => return false,
            }
        }
        "font-size" => {
            s.font = match v {
                "inherit" | "unset" => parent.font,
                "initial" | "medium" => Style::default().font,
                _ if v.ends_with("rem") => {
                    let Some(length) = rem_factor(&v[..v.len() - 3]) else {
                        return false;
                    };
                    length
                        .resolve(parent.root_font, parent.root_font)
                        .clamp(1, 128)
                }
                _ => {
                    let Some(length) = Length::parse(v) else {
                        return false;
                    };
                    length.resolve(parent.font, parent.font).clamp(1, 128)
                }
            };
        }
        "vertical-align" => {
            s.baseline_rise = match v.to_ascii_lowercase().as_str() {
                "baseline" | "initial" | "unset" => 0,
                "super" => (parent.font * 3 / 8).max(1),
                "sub" => -(parent.font / 4).max(1),
                _ => return false,
            };
        }
        "font-family" => {
            let Some(family) = font_family(v, parent.font_family) else {
                return false;
            };
            s.font_family = family;
        }
        "font-weight" => {
            s.font_weight = match v.to_ascii_lowercase().as_str() {
                "normal" | "initial" => 400,
                "bold" => 700,
                "inherit" | "unset" => parent.font_weight,
                "bolder" => match parent.font_weight {
                    1..=349 => 400,
                    350..=549 => 700,
                    550..=899 => 900,
                    w => w,
                },
                "lighter" => match parent.font_weight {
                    100..=549 => 100,
                    550..=749 => 400,
                    750..=1000 => 700,
                    w => w,
                },
                _ => match v.parse::<f32>() {
                    Ok(n) if (1.0..=1000.0).contains(&n) => n.ceil() as u16,
                    _ => return false,
                },
            };
        }
        "flex-direction" => {
            s.flex.column = match v {
                "row" => false,
                "column" => true,
                _ => return false,
            }
        }
        "flex-wrap" => {
            s.flex.wrap = match v {
                "nowrap" => false,
                "wrap" => true,
                _ => return false,
            }
        }
        "grid-template-columns" => {
            if let Some(cols) = grid::template(v) {
                s.grid.template = cols
            } else {
                return false;
            }
        }
        "grid-column" => {
            if v == "auto" {
                s.grid.span = 1
            } else if let Some(span) = v
                .strip_prefix("span ")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|n| (1..=64).contains(n))
            {
                s.grid.span = span
            } else {
                return false;
            }
        }
        "gap" => {
            if let Some(l) = Length::parse(v) {
                s.flex.gap = l;
                s.grid.gap = l
            } else {
                return false;
            }
        }
        "justify-content" => {
            s.flex.justify = match v {
                "start" | "flex-start" => Justify::Start,
                "center" => Justify::Center,
                "end" | "flex-end" => Justify::End,
                "space-between" => Justify::SpaceBetween,
                _ => return false,
            }
        }
        "flex-basis" => {
            s.flex.basis = if v == "auto" {
                None
            } else if let Some(l) = Length::parse(v) {
                Some(l)
            } else {
                return false;
            }
        }
        "flex-grow" | "flex-shrink" => {
            let Some(m) = v
                .parse::<f32>()
                .ok()
                .filter(|x| x.is_finite() && (0.0..=64.0).contains(x))
            else {
                return false;
            };
            let n = (m * 128.0).round() as u16;
            if key == "flex-grow" {
                s.flex.grow = n
            } else {
                s.flex.shrink = n
            }
        }
        "text-align" => {
            s.align = match v {
                "left" => Align::Left,
                "start" => Align::Start,
                "center" => Align::Center,
                "right" => Align::Right,
                "end" => Align::End,
                _ => return false,
            };
        }
        "white-space" => {
            s.whitespace = match v {
                "normal" => WhiteSpace::Normal,
                "nowrap" => WhiteSpace::NoWrap,
                "pre" => WhiteSpace::Pre,
                "pre-wrap" => WhiteSpace::PreWrap,
                _ => return false,
            };
        }
        "width" | "max-width" | "min-width" => {
            let val = if matches!(
                (key, v),
                ("width", "auto") | ("min-width", "auto") | ("max-width", "none")
            ) {
                None
            } else if let Some(l) = Length::parse(v) {
                Some(l)
            } else {
                return false;
            };
            match key {
                "width" => s.box_model.width = val,
                "max-width" => s.box_model.max = val,
                _ => s.box_model.min = val,
            }
        }
        "height" | "min-height" | "max-height" => {
            let val = if matches!(
                (key, v),
                ("height", "auto") | ("min-height", "auto") | ("max-height", "none")
            ) {
                None
            } else if let Some(h) = Height::parse(v) {
                Some(h)
            } else {
                return false;
            };
            match key {
                "height" => s.box_model.height = val,
                "min-height" => s.box_model.min_height = val,
                _ => s.box_model.max_height = val,
            }
        }
        "list-style-type" => {
            s.marker = match v {
                "none" => Marker::None,
                "disc" => Marker::Disc,
                "decimal" => Marker::Decimal,
                _ => return false,
            }
        }
        "border-style" => {
            s.box_model.stroke_enabled = match v {
                "solid" => true,
                "none" => false,
                _ => return false,
            }
        }
        "border-width" => {
            if let Some(l) = Length::parse(v) {
                s.box_model.stroke_width = l
            } else {
                return false;
            }
        }
        "border-color" => {
            s.stroke_color = if v.eq_ignore_ascii_case("currentColor") {
                s.stroke_alpha = 255;
                None
            } else if let Some(c) = Rgba::parse(v) {
                s.stroke_alpha = c.alpha;
                Some((c.alpha > 0).then_some(c.color))
            } else {
                return false;
            };
        }
        "border-spacing" => {
            if let Some(l) = Length::parse(v) {
                s.border_spacing = l
            } else {
                return false;
            }
        }
        "border-radius" => {
            if let Some(l) = Length::parse(v) {
                s.radius = l
            } else {
                return false;
            }
        }
        "box-sizing" => {
            s.box_model.border_box = match v {
                "border-box" => true,
                "content-box" => false,
                _ => return false,
            };
        }
        k if MARGIN.contains(&k) => {
            if let Some(l) = Margin::parse(v) {
                s.box_model.margin[MARGIN.iter().position(|i| *i == k).unwrap()] = l;
            } else {
                return false;
            }
        }
        k if PAD.contains(&k) => {
            if let Some(l) = Length::parse(v) {
                s.box_model.padding[PAD.iter().position(|i| *i == k).unwrap()] = l;
            } else {
                return false;
            }
        }
        "text-decoration" => {
            s.underline = match v {
                "underline" => true,
                "none" => false,
                _ => return false,
            }
        }
        _ => return false,
    };
    true
}
fn enabled_media(media: Option<&str>, width: i32, height: Option<i32>) -> bool {
    media.map_or(true, |m| {
        m.trim().is_empty() || media_matches(m, width, height)
    })
}
impl Sheet {
    pub fn parse(source: &str) -> Self {
        Self::parse_at(source, 800)
    }
    pub fn parse_at(source: &str, width: i32) -> Self {
        let mut sheet = Self::default();
        Program::compile(source).apply_to(width, None, &mut sheet);
        sheet
    }
    pub(crate) fn document(
        d: &Document,
        assets: &Assets,
        width: i32,
        height: Option<i32>,
    ) -> (Self, Vec<String>) {
        let mut sheets = Self::default();
        let mut warnings = vec![];
        let mut budget = 1_000_000;
        for (i, n) in d.nodes.iter().enumerate() {
            let css = match n.tag() {
                "style" if enabled_media(n.attr("media"), width, height) => {
                    let Some(css) = assets.inline_stylesheet(i, || d.text(i)) else {
                        warnings.push("Inline stylesheets exceed document budget".into());
                        break;
                    };
                    css
                }
                "link"
                    if n.attr("rel").is_some_and(|v| {
                        v.split_ascii_whitespace()
                            .any(|w| w.eq_ignore_ascii_case("stylesheet"))
                    }) && n.attr("disabled").is_none()
                        && enabled_media(n.attr("media"), width, height) =>
                {
                    let href = n.attr("href").unwrap_or("");
                    let css = assets.stylesheet(href);
                    if let Some(css) = css {
                        css
                    } else {
                        if warnings.len() < 64 {
                            warnings.push(format!("Unavailable stylesheet: {href}"));
                        }
                        continue;
                    }
                }
                _ => continue,
            };
            if css.bytes() > budget {
                warnings.push("Stylesheets exceed document budget".into());
                break;
            }
            budget -= css.bytes();
            css.apply_to(width, height, &mut sheets);
        }
        (sheets, warnings)
    }
    pub fn style(&self, doc: &Document, id: Id, parent: &Style) -> Style {
        let n = &doc.nodes[id];
        let mut s = Style {
            color: parent.color,
            ink_alpha: parent.ink_alpha,
            font: parent.font,
            root_font: parent.root_font,
            font_family: parent.font_family,
            font_weight: parent.font_weight,
            leading: parent.leading,
            align: parent.align,
            dir: parent.dir,
            whitespace: parent.whitespace,
            marker: parent.marker,
            underline: parent.underline,
            ..Default::default()
        };
        match n.tag() {
            "#document" | "html" | "body" | "section" | "article" | "aside" | "main" | "div"
            | "details" | "summary" | "p" | "header" | "footer" | "h1" | "h2" | "h3" | "h4"
            | "h5" | "h6" | "pre" | "figure" | "figcaption" | "ul" | "ol" | "li" | "nav"
            | "blockquote" | "dl" | "dt" | "dd" => s.display = Display::Block,
            "table" => s.display = Display::Table,
            "caption" | "thead" | "tbody" | "tfoot" | "tr" | "th" | "td" => {
                s.display = Display::Block
            }
            "col" | "colgroup" => s.display = Display::None,
            "script" | "style" | "head" | "title" | "meta" | "link" | "template" => {
                s.display = Display::None
            }
            _ => {}
        }
        match n.tag() {
            "th" | "caption" => s.align = Align::Center,
            "dl" => {
                s.box_model.margin[0] = Margin::Length(Length::Px(6000));
                s.box_model.margin[2] = Margin::Length(Length::Px(6000));
            }
            "ul" => s.marker = Marker::Disc,
            "ol" => s.marker = Marker::Decimal,
            "h1" => {
                s.font = 36;
                s.box_model.margin = [Margin::Length(Length::Px(8000)); 4]
            }
            "h2" => {
                s.font = 26;
                s.box_model.margin = [Margin::Length(Length::Px(6000)); 4]
            }
            "sup" | "sub" => {
                s.font = (parent.font * 3 / 4).max(1);
                s.baseline_rise = if n.tag() == "sup" {
                    (parent.font * 3 / 8).max(1)
                } else {
                    -(parent.font / 4).max(1)
                };
            }
            "small" => s.font = (parent.font * 5 / 6).max(1),
            "strong" | "b" => {
                s.font_weight = match parent.font_weight {
                    1..=349 => 400,
                    350..=549 => 700,
                    550..=899 => 900,
                    w => w,
                }
            }
            "code" | "kbd" | "samp" => s.font_family = Family::Monospace,
            "pre" => {
                s.whitespace = WhiteSpace::Pre;
                s.font_family = Family::Monospace;
            }

            "p" => s.box_model.margin = [Margin::Length(Length::Px(6000)); 4],
            "a" => {
                s.color = Color(124, 30, 74);
                s.underline = true
            }
            _ => {}
        }
        // A hidden element is absent from the default visual layout. As in a
        // browser UA rule, an explicitly authored display value can override it.
        if n.attr("hidden").is_some() {
            s.display = Display::None;
        }
        if let Some(dir) = n.attr("dir") {
            match dir.to_ascii_lowercase().as_str() {
                "ltr" => s.dir = Direction::Ltr,
                "rtl" => s.dir = Direction::Rtl,
                "auto" => s.dir = Direction::Auto,
                _ => {}
            }
        }
        let inline = n.attr("style").map(decls).unwrap_or_default();
        let mut matches = Vec::new();
        for i in self.index.candidates(n) {
            let rule = &self.rules[i];
            if rule.selector.matches(doc, id) {
                matches.push(rule);
            }
        }
        let declarations = matches
            .iter()
            .flat_map(|rule| {
                rule.decls
                    .iter()
                    .map(move |d| (d, false, rule.selector.rank))
            })
            .chain(inline.iter().map(|d| (d, true, (0, 0, 0))));
        let mut local = palette_vars::Decls::new();
        let mut direction_rank = None;
        for (i, (d, inside, sp)) in declarations.clone().enumerate() {
            let priority = (d.important, inside, sp, i);
            if d.key.starts_with("--") {
                palette_vars::consider(&mut local, &d.key, &d.value, priority);
            } else if d.key == "direction" && direction_rank.is_none_or(|old| priority >= old) {
                if let Some(dir) = declared_direction(&d.value, parent.dir) {
                    direction_rank = Some(priority);
                    s.dir = dir;
                }
            }
        }
        if n.tag() == "dd" {
            let start = if s.dir == Direction::Rtl { 1 } else { 3 };
            s.box_model.margin[start] = Margin::Length(Length::Px(26000));
        }
        s.palette = parent.palette.cascade(&local);
        let mut rank: BTreeMap<String, (bool, bool, (u16, u16, u16), usize)> = BTreeMap::new();
        let mut idx = 0;
        let mut specified_leading = None;
        let mut current_paper = false;
        let mut consider = |d: &Declaration, inline: bool, sp: (u16, u16, u16)| {
            idx += 1;
            let r = (d.important, inline, sp, idx);
            if d.key == "direction" {
                return;
            }
            let key = if d.key == "background" {
                "background-color"
            } else {
                logical_key(d.key.as_str(), s.dir)
            };
            if rank.get(key).is_some_and(|old| r < *old) {
                return;
            }
            let palette_ref = matches!(key, "color" | "background-color" | "border-color")
                && Palette::is_ref(&d.value);
            let resolved = palette_ref.then(|| s.palette.resolve(&d.value)).flatten();
            let color_value = if palette_ref {
                resolved.as_deref()
            } else {
                Some(d.value.as_str())
            };
            let current = color_value.is_some_and(|v| v.eq_ignore_ascii_case("currentColor"));
            let valid = if key == "background-color" && current {
                true
            } else if key == "color" && current {
                s.color = parent.color;
                s.ink_alpha = parent.ink_alpha;
                true
            } else if palette_ref {
                // A winning variable which is missing or does not yield a color is
                // invalid at computed-value time: an older declaration does not reappear.
                if !resolved
                    .as_deref()
                    .is_some_and(|v| apply(&mut s, key, v, parent))
                {
                    match key {
                        "color" => {
                            s.color = parent.color;
                            s.ink_alpha = parent.ink_alpha;
                        }
                        "background-color" => {
                            s.bg = None;
                            s.bg_alpha = 255;
                        }
                        _ => {
                            s.stroke_color = None;
                            s.stroke_alpha = 255;
                        }
                    }
                }
                true
            } else if key == "line-height" {
                SpecifiedLeading::parse(&d.value, parent.leading)
                    .map(|p| specified_leading = Some(p))
                    .is_some()
            } else {
                apply(&mut s, key, &d.value, parent)
            };
            if valid {
                if key == "background-color" {
                    current_paper = current;
                }
                rank.insert(key.into(), r);
            }
        };
        for (d, inside, sp) in declarations {
            if !d.key.starts_with("--") {
                consider(d, inside, sp);
            }
        }
        if current_paper {
            s.bg = (s.ink_alpha > 0).then_some(s.color);
            s.bg_alpha = s.ink_alpha;
        }
        if n.tag() == "html" {
            s.root_font = s.font;
        }
        if let Some(leading) = specified_leading {
            s.leading = leading.compute(s.font, s.root_font);
        }
        // An inline descendant follows the inline subtree's reference baseline.
        // Its own auto/baseline offset is zero, not a reset of an enclosing sup.
        s.baseline_rise = if s.display == Display::Inline {
            (s.baseline_rise + parent.baseline_rise).clamp(-128, 128)
        } else {
            0
        };
        s
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cascade() {
        let d = Document::parse("<p class='a b' id='q' style='color:#456'>ok</p>").unwrap();
        let sheet = Sheet::parse(
            "#q{color:#000} .b{color:#abc !important}.b{color:nope !important}p{margin:8px}",
        );
        let s = sheet.style(
            &d,
            d.nodes.iter().position(|n| n.tag() == "p").unwrap(),
            &Style::default(),
        );
        assert_eq!(s.color, Color(170, 187, 204));
        assert_eq!(s.box_model.block(200, 18).margin_t, 8);
    }
    #[test]
    fn logical_edges_share_physical_cascade_in_fixed_writing_directions() {
        let doc = Document::parse("<p id=r>Right</p><p id=l dir=ltr>Left</p>").unwrap();
        let sheet = Sheet::parse(
            "#r{ margin-inline:24px 12px; margin-block:4px 8px; padding-inline:5px 9px;
                 padding-block:7px 11px; direction:RTL; max-inline-size:240px;
                 margin-left:3px !important; padding-right:7px !important;
                 padding-inline-start:13px !important; padding-block:50px broken;}
              p{direction:ltr;margin-inline-start:77px;}
              #l{padding-inline-start:15px; padding-left:5px; padding-inline-end:20px;
                  inline-size:180px; block-size:44px; direction:inherit;}",
        );
        let at = |name| {
            doc.nodes
                .iter()
                .position(|n| n.attr("id") == Some(name))
                .unwrap()
        };
        let parent = Style::default();
        let r = sheet.style(&doc, at("r"), &parent);
        assert_eq!(r.dir, Direction::Rtl);
        assert_eq!(r.box_model.max, Some(Length::Px(240000)));
        let b = r.box_model.block(500, 18);
        assert_eq!((b.margin_t, b.margin_b, b.margin_l), (4, 8, 3));
        assert_eq!(r.box_model.margin[1], Margin::Length(Length::Px(24000)));
        assert_eq!(b.pad, [7, 13, 11, 9]);
        let l = sheet.style(&doc, at("l"), &parent);
        assert_eq!(l.dir, Direction::Ltr);
        assert_eq!(l.box_model.width, Some(Length::Px(180000)));
        assert_eq!(l.box_model.block(500, 18).pad, [0, 20, 0, 5]);
        assert_eq!(
            l.box_model.vertical(None, Some(600), 18, 0).outer_height(0),
            44
        );
    }
    fn matching_positions(sheet: &Sheet, doc: &Document, id: Id, indexed: bool) -> Vec<usize> {
        let matches = |i: &usize| sheet.rules[*i].selector.matches(doc, id);
        if indexed {
            sheet
                .index
                .candidates(&doc.nodes[id])
                .into_iter()
                .filter(matches)
                .collect()
        } else {
            (0..sheet.rules.len()).filter(matches).collect()
        }
    }

    #[test]
    fn exact_declaration_sharing_keeps_media_and_order_distinct() {
        let p = Program::compile(
            ".a {color:#093} @media(max-width:500px){.b{ color:#093 }} .b{color:#ff0}",
        );
        assert_eq!(p.rules.len(), 3);
        assert!(Arc::ptr_eq(&p.rules[0].decls, &p.rules[1].decls));
        assert!(!Arc::ptr_eq(&p.rules[0].when, &p.rules[1].when));
        assert!(!Arc::ptr_eq(&p.rules[0].decls, &p.rules[2].decls));
        let input = Document::parse("<p class='a b'>Visible note</p>").unwrap();
        let id = input.nodes.iter().position(|n| n.tag() == "p").unwrap();
        for width in [340, 780] {
            let mut s = Sheet::default();
            p.apply_to(width, None, &mut s);
            assert_eq!(
                s.style(&input, id, &Style::default()).color,
                Color(255, 255, 0)
            );
        }
    }

    #[test]
    fn indexed_candidates_equal_full_scan_in_authored_order() {
        let css = "*{color:#ebc} p{color:#abc} :root [data-ledger]{color:#eaf}
                   .note, #marker{color:#123} main > P.note{color:#678 !important}
                   [lang='en'] .note.featured{color:#fff} @media (max-width: 500px) { p.note{color:#ff0} }
                   [data-ledger]{color:#fff} #marker.note{color:#efe} .Note{color:#000}";
        let doc = Document::parse("<main lang=en><p class='note featured note' id=marker data-ledger>One</p><p class=Note>Two</p><aside>Three</aside></main>").unwrap();
        for width in [360, 800] {
            let sheet = Sheet::parse_at(css, width);
            for (id, _) in doc.nodes.iter().enumerate() {
                let wanted = matching_positions(&sheet, &doc, id, false);
                assert_eq!(
                    matching_positions(&sheet, &doc, id, true),
                    wanted,
                    "width {width}, node {id}"
                );
            }
        }
    }

    #[test]
    #[ignore = "development benchmark; selector matching only, not a whole page load"]
    fn measure_article_selector_index() {
        let mut css = String::new();
        for i in 0..3400 {
            use std::fmt::Write as _;
            writeln!(&mut css, ".style{i}{{color:#223348}}").unwrap();
        }
        css.push_str("body { color:#eee } :root [data-caption]{color:#abc} p.reading > span{color:#445} .reading{margin:8px}");
        let mut html = "<article><h1>Reading fixture</h1>".to_owned();
        for i in 0..600 {
            use std::fmt::Write as _;
            writeln!(&mut html, "<p class='reading style{}' data-caption><span>Own synthetic article note {i}.</span></p>", i*5).unwrap();
        }
        html.push_str("</article>");
        let d = Document::parse(&html).unwrap();
        let sheet = Sheet::parse(&css);
        let all: usize = d.nodes.len() * sheet.rules.len();
        let candidates: usize = d
            .nodes
            .iter()
            .map(|n| sheet.index.candidates(n).len())
            .sum();
        let checks = |indexed| {
            d.nodes.iter().enumerate().fold(0usize, |acc, (id, _)| {
                let v = matching_positions(
                    std::hint::black_box(&sheet),
                    std::hint::black_box(&d),
                    id,
                    indexed,
                );
                acc ^ v
                    .iter()
                    .fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b + 1))
            })
        };
        let sum = checks(false);
        assert_eq!(sum, checks(true));
        let mut full = Vec::new();
        let mut indexed = Vec::new();
        for _ in 0..7 {
            let started = std::time::Instant::now();
            assert_eq!(std::hint::black_box(checks(false)), sum);
            full.push(started.elapsed());
            let started = std::time::Instant::now();
            assert_eq!(std::hint::black_box(checks(true)), sum);
            indexed.push(started.elapsed());
        }
        full.sort_unstable();
        indexed.sort_unstable();
        println!("owned selector benchmark: nodes={}, rules={}, full_candidates={}, indexed_candidates={}, full_median_ms={:.2}, indexed_median_ms={:.2}",
                d.nodes.len(), sheet.rules.len(), all, candidates, full[3].as_secs_f64()*1000., indexed[3].as_secs_f64()*1000.);
    }

    #[test]
    fn source_order() {
        let d = Document::parse("<a>link</a>").unwrap();
        let sheet = Sheet::parse("a{background:#000} a{background-color:#fff}");
        assert_eq!(
            sheet
                .style(
                    &d,
                    d.nodes.iter().position(|n| n.tag() == "a").unwrap(),
                    &Style::default()
                )
                .bg,
            Some(Color(255, 255, 255))
        );
    }
}
