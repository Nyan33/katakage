//! An intentionally bounded CSS subset for static, local documents.
use crate::css_rules::{media_matches, strip_comments, Rules};
use crate::{
    dom::{Document, Id},
    resource,
    selector::Selector,
};
use std::collections::BTreeMap;
use std::path::Path;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Color(pub u8, pub u8, pub u8);
impl Color {
    pub fn parse(t: &str) -> Option<Self> {
        match t.trim().to_ascii_lowercase().as_str() {
            "white" => Some(Self(255, 255, 255)),
            "black" => Some(Self(0, 0, 0)),
            "red" => Some(Self(255, 0, 0)),
            "blue" => Some(Self(0, 0, 255)),
            t => {
                let s = t.strip_prefix('#')?;
                if !s.is_ascii() {
                    return None;
                }
                let v = if s.len() == 3 {
                    s.chars().flat_map(|x| [x, x]).collect::<String>()
                } else {
                    s.into()
                };
                if v.len() != 6 {
                    return None;
                }
                let n = u32::from_str_radix(&v, 16).ok()?;
                Some(Self((n >> 16) as u8, (n >> 8) as u8, n as u8))
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Block,
    Inline,
    None,
}
#[derive(Clone, Debug)]
pub struct Style {
    pub display: Display,
    pub color: Color,
    pub bg: Option<Color>,
    pub font: i32,
    pub leading: i32,
    pub padding: i32,
    pub margin: i32,
    pub width: Option<i32>,
    pub underline: bool,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            display: Display::Inline,
            color: Color(35, 34, 36),
            bg: None,
            font: 18,
            leading: 0,
            padding: 0,
            margin: 0,
            width: None,
            underline: false,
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
    decls: Vec<Declaration>,
}
#[derive(Debug, Default)]
pub struct Sheet(Vec<Rule>);
fn decls(t: &str) -> Vec<Declaration> {
    t.split(';')
        .filter_map(|s| {
            let (k, v) = s.split_once(':')?;
            let v = v.trim();
            let base = v.strip_suffix("!important");
            Some(Declaration {
                key: k.trim().to_ascii_lowercase(),
                value: base.unwrap_or(v).trim().to_owned(),
                important: base.is_some(),
            })
        })
        .collect()
}
fn px(v: &str) -> Option<i32> {
    let x = v
        .strip_suffix("px")
        .or_else(|| (v == "0").then_some(v))?
        .trim()
        .parse::<i32>()
        .ok()?;
    (0..=4096).contains(&x).then_some(x)
}
fn apply(s: &mut Style, key: &str, v: &str) -> bool {
    match key {
        "color" => {
            if let Some(c) = Color::parse(v) {
                s.color = c
            } else {
                return false;
            }
        }
        "background" | "background-color" => {
            if v == "transparent" {
                s.bg = None
            } else if let Some(c) = Color::parse(v) {
                s.bg = Some(c)
            } else {
                return false;
            }
        }
        "display" => {
            s.display = match v {
                "block" => Display::Block,
                "inline" => Display::Inline,
                "none" => Display::None,
                _ => return false,
            }
        }
        "font-size" => {
            if let Some(n) = px(v) {
                s.font = n.clamp(1, 128)
            } else {
                return false;
            }
        }
        "line-height" => {
            if v == "normal" {
                s.leading = 0
            } else if let Some(n) = px(v) {
                s.leading = n
            } else {
                return false;
            }
        }
        "padding" => {
            if let Some(n) = px(v) {
                s.padding = n
            } else {
                return false;
            }
        }
        "margin" => {
            if let Some(n) = px(v) {
                s.margin = n
            } else {
                return false;
            }
        }
        "width" => {
            if v == "auto" {
                s.width = None
            } else if let Some(n) = px(v) {
                s.width = Some(n)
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
fn enabled_media(media: Option<&str>, width: i32) -> bool {
    media.map_or(true, |m| m.trim().is_empty() || media_matches(m, width))
}
impl Sheet {
    pub fn parse(source: &str) -> Self {
        Self::parse_at(source, 800)
    }
    pub fn parse_at(source: &str, width: i32) -> Self {
        let cleaned = strip_comments(source);
        let mut rules = vec![];
        fn add(source: &str, w: i32, depth: usize, out: &mut Vec<Rule>) {
            if depth > 16 {
                return;
            }
            for (head, body) in Rules::new(source) {
                if out.len() >= 4096 {
                    break;
                }
                if let Some(q) = head
                    .strip_prefix("@media")
                    .filter(|q| q.starts_with(char::is_whitespace))
                {
                    if media_matches(q, w) {
                        add(body, w, depth + 1, out)
                    }
                } else if !head.starts_with('@') {
                    let ds = decls(body);
                    for s in head.split(',').take(64) {
                        if let Some(selector) = Selector::parse(s) {
                            out.push(Rule {
                                selector,
                                decls: ds.clone(),
                            })
                        }
                    }
                }
            }
        }
        add(&cleaned, width, 0, &mut rules);
        Self(rules)
    }
    pub fn document(d: &Document, root: &Path, page: &Path, width: i32) -> (Self, Vec<String>) {
        let mut sheets = Self::default();
        let mut warnings = vec![];
        let mut budget = 1_000_000;
        for (i, n) in d.nodes.iter().enumerate() {
            let css = match n.tag() {
                "style" if enabled_media(n.attr("media"), width) => d.text(i),
                "link"
                    if n.attr("rel").is_some_and(|v| {
                        v.split_ascii_whitespace()
                            .any(|w| w.eq_ignore_ascii_case("stylesheet"))
                    }) && n.attr("disabled").is_none()
                        && enabled_media(n.attr("media"), width) =>
                {
                    let href = n.attr("href").unwrap_or("");
                    let css = resource::local(root, page, href)
                        .ok()
                        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("css"))
                        .and_then(|p| resource::text(&p, budget.min(262_144) as u64).ok());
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
            if css.len() > budget {
                warnings.push("Stylesheets exceed document budget".into());
                break;
            }
            budget -= css.len();
            sheets.0.extend(Self::parse_at(&css, width).0);
        }
        (sheets, warnings)
    }
    pub fn style(&self, doc: &Document, id: Id, parent: &Style) -> Style {
        let n = &doc.nodes[id];
        let mut s = Style {
            color: parent.color,
            font: parent.font,
            leading: parent.leading,
            underline: parent.underline,
            ..Default::default()
        };
        match n.tag() {
            "#document" | "html" | "body" | "section" | "article" | "aside" | "main" | "div"
            | "p" | "header" | "footer" | "h1" | "h2" | "figure" | "ul" | "li" | "nav" => {
                s.display = Display::Block
            }
            "script" | "style" | "head" | "title" | "meta" | "link" | "template" => {
                s.display = Display::None
            }
            _ => {}
        }
        match n.tag() {
            "h1" => {
                s.font = 36;
                s.margin = 8
            }
            "h2" => {
                s.font = 26;
                s.margin = 6
            }
            "p" => s.margin = 6,
            "a" => {
                s.color = Color(124, 30, 74);
                s.underline = true
            }
            _ => {}
        }
        let mut rank: BTreeMap<String, (bool, bool, (u16, u16, u16), usize)> = BTreeMap::new();
        let mut idx = 0;
        let mut consider = |d: &Declaration, inline: bool, sp: (u16, u16, u16)| {
            idx += 1;
            let r = (d.important, inline, sp, idx);
            let key = if d.key == "background" {
                "background-color"
            } else {
                d.key.as_str()
            };
            if rank.get(key).map_or(true, |old| r >= *old) && apply(&mut s, key, &d.value) {
                rank.insert(key.into(), r);
            }
        };
        for rule in &self.0 {
            if rule.selector.matches(doc, id) {
                for d in &rule.decls {
                    consider(d, false, rule.selector.rank)
                }
            }
        }
        if let Some(attr) = n.attr("style") {
            for d in decls(attr) {
                consider(&d, true, (0, 0, 0))
            }
        }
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
        assert_eq!(s.margin, 8);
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
