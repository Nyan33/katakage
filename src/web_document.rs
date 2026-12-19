//! Received data for the static web renderer. All bytes arrive in memory.
//! This module cannot open a socket, local file, or last-used fixture root.
pub use crate::web_style_import::{leading_stylesheet_imports, StyleImport, MAX_STYLE_IMPORTS};
use crate::{css::Program, dom::Document};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    Stylesheet,
    Image,
}

#[derive(Clone, Copy, Debug)]
pub enum ImageMedia {
    Png,
    Jpeg,
    Svg,
    WebP,
}

/// Immutable, bounded DOM parsed from one received response. A revisited lab
/// page can reuse this tree without storing a second raw HTML copy or sharing
/// per-view focus, disclosure or form choice state.
#[derive(Clone)]
pub struct WebMarkup {
    pub(crate) document: Arc<Document>,
    bytes: usize,
}
impl WebMarkup {
    pub fn parse(html: &str) -> Result<Self, String> {
        Ok(Self {
            document: Arc::new(Document::parse(html)?),
            bytes: html.len(),
        })
    }
    pub fn source_bytes(&self) -> usize {
        self.bytes
    }
    /// Byte-like cache accounting, not an operating-system memory measurement.
    pub fn cache_charge(&self) -> usize {
        self.bytes
            .saturating_add(self.document.nodes.len().saturating_mul(128))
    }

    /// First declared document base with an href, if present in the head.
    /// This grants no authority. The navigation/transport owner decides if
    /// that reference is allowed and keeps the response URL authoritative.
    pub fn first_base_reference(&self) -> Option<&str> {
        let doc = &self.document;
        let head = doc.nodes.iter().find(|n| {
            n.tag() == "head" && n.parent.is_some_and(|p| doc.nodes[p].tag() == "html")
        })?;
        head.children.iter().find_map(|&id| {
            let item = &doc.nodes[id];
            (item.tag() == "base").then(|| item.attr("href")).flatten()
        })
    }

    /// Syntaxes directly consumed by the renderer. These references grant no
    /// authority: the caller must approve each URL before making any request.
    pub fn asset_references(&self) -> Vec<(Kind, String)> {
        let doc = &self.document;
        let mut unique = BTreeSet::new();
        let mut result = Vec::new();
        let mut add = |kind, value: &str| {
            let v = value.trim();
            if result.len() < 48
                && !v.is_empty()
                && v.len() <= 2048
                && unique.insert((kind, v.to_owned()))
            {
                result.push((kind, v.to_owned()));
            }
        };
        for n in &doc.nodes {
            match n.tag() {
                "link"
                    if n.attr("disabled").is_none()
                        && n.attr("rel").is_some_and(|s| {
                            s.split_ascii_whitespace()
                                .any(|token| token.eq_ignore_ascii_case("stylesheet"))
                        }) =>
                {
                    if let Some(href) = n.attr("href") {
                        add(Kind::Stylesheet, href);
                    }
                }
                "img" | "source"
                    if n.tag() == "img"
                        || n.parent.is_some_and(|p| doc.nodes[p].tag() == "picture") =>
                {
                    if n.tag() == "img" {
                        if let Some(src) = n.attr("src") {
                            add(Kind::Image, src);
                        }
                    }
                    // Same bounded candidate list as the renderer. This HTML
                    // inventory does not grant authority to arbitrary attributes
                    // or to any resource declared by the contents of CSS.
                    if let Some(set) = n.attr("srcset").filter(|s| s.len() <= 8192) {
                        for part in set.split(',').take(32) {
                            if let Some(src) = part.split_ascii_whitespace().next() {
                                add(Kind::Image, src);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        result
    }
}

const SHARED_STYLE_SOURCE_BUDGET: usize = 262_144;
/// A separately parsed piece of CSS in one received linked stylesheet.
pub struct CssPiece {
    pub source: Arc<str>,
    pub media: Option<String>,
}
struct ReceivedStyle {
    parts: Vec<CssPiece>,
    bytes: usize,
    compiled: Option<OnceLock<Arc<Program>>>,
}

#[derive(Default)]
pub struct StaticResources {
    styles: BTreeMap<String, ReceivedStyle>,
    images: BTreeMap<String, (ImageMedia, Arc<[u8]>)>,
    bytes: usize,
    shared_style_bytes: usize,
}
impl StaticResources {
    pub fn cache_charge(&self) -> usize {
        self.bytes
            .saturating_add(self.shared_style_bytes.saturating_mul(8))
    }
    fn room(&self, len: usize) -> bool {
        self.styles.len() + self.images.len() < 48
            && len <= (4 * 1024 * 1024usize).saturating_sub(self.bytes)
    }
    pub fn add_style(&mut self, reference: String, data: Arc<str>) -> bool {
        self.add_style_group(
            reference,
            vec![CssPiece {
                source: data,
                media: None,
            }],
        )
    }
    pub fn add_style_group(&mut self, reference: String, parts: Vec<CssPiece>) -> bool {
        let bytes = parts
            .iter()
            .fold(0usize, |n, p| n.saturating_add(p.source.len()));
        if reference.len() <= 2048
            && (1..=MAX_STYLE_IMPORTS + 1).contains(&parts.len())
            && parts
                .iter()
                .all(|p| p.media.as_ref().is_none_or(|m| m.len() <= 256))
            && bytes <= 262144
            && self.room(bytes)
            && !self.styles.contains_key(&reference)
        {
            self.bytes += bytes;
            let share = bytes <= SHARED_STYLE_SOURCE_BUDGET.saturating_sub(self.shared_style_bytes);
            if share {
                self.shared_style_bytes += bytes;
            }
            self.styles.insert(
                reference,
                ReceivedStyle {
                    parts,
                    bytes,
                    compiled: share.then(OnceLock::new),
                },
            );
            true
        } else {
            false
        }
    }
    pub fn add_image(&mut self, reference: String, media: ImageMedia, data: Arc<[u8]>) -> bool {
        if reference.len() <= 2048
            && data.len() <= 2 * 1024 * 1024
            && self.room(data.len())
            && !self.images.contains_key(&reference)
        {
            self.bytes += data.len();
            self.images.insert(reference, (media, data));
            true
        } else {
            false
        }
    }
    /// Share only immutable, already-received CSS within this one document.
    /// The caller still accounts the original bytes and evaluates each rule
    /// against its own viewport. No global, container-crossing, or disk cache.
    pub(crate) fn style_program(&self, href: &str, limit: usize) -> Option<Arc<Program>> {
        let style = self.styles.get(href.trim())?;
        if style.bytes > limit {
            return None;
        }
        let compile = || Arc::new(Program::compile_cascade(&style.parts));
        Some(match &style.compiled {
            Some(memo) => memo.get_or_init(compile).clone(),
            None => compile(),
        })
    }
    pub(crate) fn image(&self, src: &str) -> Option<(ImageMedia, &[u8])> {
        self.images
            .get(src.trim())
            .map(|(kind, b)| (*kind, b.as_ref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_revisits_can_reuse_css_without_sharing_another_documents_program() {
        let raw: Arc<str> = "main {color:#b4dbee}".into();
        let mut a = StaticResources::default();
        let mut b = StaticResources::default();
        assert!(a.add_style("same.css".into(), raw.clone()));
        assert!(b.add_style("same.css".into(), raw));
        let p = a.style_program("same.css", 250).unwrap();
        assert!(Arc::ptr_eq(
            &p,
            &a.style_program(" same.css ", 250).unwrap()
        ));
        assert!(!Arc::ptr_eq(&p, &b.style_program("same.css", 250).unwrap()));
        assert!(a.style_program("same.css", 3).is_none());
        let generous = Arc::<str>::from("body{}".repeat(40000));
        assert!(a.add_style("large.css".into(), generous.clone()));
        assert!(a.add_style("over-total-reuse.css".into(), generous));
        let p = a.style_program("over-total-reuse.css", 262_144).unwrap();
        let q = a.style_program("over-total-reuse.css", 262_144).unwrap();
        assert!(
            !Arc::ptr_eq(&p, &q),
            "over-budget program must not be retained by shared storage"
        );
    }

    #[test]
    fn base_inventory_is_the_first_declared_href_in_head_only() {
        let html = "<base target=_blank><base href='../content/'><base href='/second/'><p>Owned reading</p>";
        assert_eq!(
            WebMarkup::parse(html).unwrap().first_base_reference(),
            Some("../content/")
        );
        let html = "<head><title>Owned reading</title></head><body><p>Note</p><base href='/elsewhere/'></body>";
        assert!(WebMarkup::parse(html)
            .unwrap()
            .first_base_reference()
            .is_none());
    }

    #[test]
    fn only_direct_static_document_assets_are_inventory_entries() {
        let html = r#"<base href="https://other.invalid"><meta http-equiv=refresh content="0;url=ignored">
            <link rel=stylesheet href="article.css"><link rel=stylesheet disabled href="off.css">
            <script src="program.js"></script><iframe src="friend.html"></iframe>
            <img src="plate.png" srcset="plate.png 1x, large.png 2x">
            <picture><source srcset="wide.png 2x"><img src="plate.png"></picture>
            <style>@import url(more.css)</style>"#;
        assert_eq!(
            WebMarkup::parse(html).unwrap().asset_references(),
            [
                (Kind::Stylesheet, "article.css".into()),
                (Kind::Image, "plate.png".into()),
                (Kind::Image, "large.png".into()),
                (Kind::Image, "wide.png".into()),
            ]
        );
    }
}
