use crate::{
    dom::Document,
    resource::{self, Image},
};
use std::path::Path;
const SIDE: usize = 48;

/// Individual page icon, decoded as straight-alpha RGBA8. Transparent margins
/// preserve the aspect ratio in the fixed-size square. No path is exposed.
#[derive(Clone, Debug)]
pub struct PageIcon {
    rgba: Box<[u8]>,
}
impl PageIcon {
    pub fn side(&self) -> u32 {
        SIDE as u32
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
    fn new(img: Image) -> Self {
        let longest = img.width.max(img.height);
        let width = (img.width * SIDE / longest).max(1);
        let height = (img.height * SIDE / longest).max(1);
        let left = (SIDE - width) / 2;
        let top = (SIDE - height) / 2;
        let mut pixels = vec![0; SIDE * SIDE * 4];
        for y in 0..height {
            for x in 0..width {
                let v = ((2 * y + 1) * img.height / (2 * height)) * img.width
                    + (2 * x + 1) * img.width / (2 * width);
                let out = ((top + y) * SIDE + left + x) * 4;
                pixels[out..out + 3].copy_from_slice(&img.rgb[3 * v..3 * v + 3]);
                pixels[out + 3] = img.alpha.as_ref().map_or(255, |a| a[v]);
            }
        }
        Self {
            rgba: pixels.into_boxed_slice(),
        }
    }
}

pub(super) fn load(root: &Path, path: &Path, document: &Document) -> Option<PageIcon> {
    let head = document.nodes.iter().find(|n| {
        n.tag() == "head" && n.parent.is_some_and(|p| document.nodes[p].tag() == "html")
    })?;
    head.children
        .iter()
        .rev()
        .filter_map(|&id| {
            let node = &document.nodes[id];
            if node.tag() != "link"
                || !node
                    .attr("rel")?
                    .split_ascii_whitespace()
                    .any(|r| r.eq_ignore_ascii_case("icon"))
            {
                return None;
            }
            node.attr("href").map(str::trim).filter(|s| !s.is_empty())
        })
        .take(8)
        .find_map(|href| {
            let loc = resource::location(root, path, href).ok()?;
            if loc.fragment.is_some() {
                return None;
            }
            Image::load_icon(&loc.path)
        })
        .map(PageIcon::new)
}
