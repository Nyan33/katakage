//! Received data for the static web renderer. All bytes arrive in memory.
//! This module cannot open a socket, local file, or last-used fixture root.
use crate::dom::Document;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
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
}

/// Immutable, bounded DOM parsed from one received response. A revisited lab
/// page can reuse this tree without storing a second raw HTML copy or sharing
/// per-view focus, disclosure or form choice state.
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
                    // Same bounded list semantics as the renderer. Author URLs in
                    // other attributes, CSS @import or <base> are not consulted.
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

#[derive(Default)]
pub struct StaticResources {
    styles: BTreeMap<String, Arc<str>>,
    images: BTreeMap<String, (ImageMedia, Arc<[u8]>)>,
    bytes: usize,
}
impl StaticResources {
    fn room(&self, len: usize) -> bool {
        self.styles.len() + self.images.len() < 48
            && len <= (4 * 1024 * 1024usize).saturating_sub(self.bytes)
    }
    pub fn add_style(&mut self, reference: String, data: Arc<str>) -> bool {
        if reference.len() <= 2048
            && data.len() <= 262144
            && self.room(data.len())
            && !self.styles.contains_key(&reference)
        {
            self.bytes += data.len();
            self.styles.insert(reference, data);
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
    pub(crate) fn style(&self, href: &str) -> Option<&str> {
        self.styles.get(href.trim()).map(|b| b.as_ref())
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
