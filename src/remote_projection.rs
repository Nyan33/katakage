//! Browser-consumable output of a separately sandboxed renderer. Unlike a
//! document, a projection has no markup, encoded assets or local capabilities.
use crate::{layout::Rect, paint::Surface, resource::Image};
use std::sync::Arc;

#[derive(Clone)]
pub struct ProjectedLink {
    pub rect: Rect,
    pub label: String,
    /// The caller must enforce its own navigation policy before activation.
    pub destination: String,
}
#[derive(Clone)]
pub struct ProjectedHeading {
    pub rect: Rect,
    pub label: String,
    pub level: u8,
}

pub struct RemoteRaster {
    pub css_width: i32,
    pub css_height: i32,
    pub scale: f32,
    pub offset: i32,
    pub page_height: i32,
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}
pub struct RemoteSemantics {
    pub title: String,
    pub text: String,
    pub links: Vec<ProjectedLink>,
    pub headings: Vec<ProjectedHeading>,
}
pub struct RemoteProjection {
    pub(crate) css_width: i32,
    pub(crate) css_height: i32,
    pub(crate) scale: f32,
    pub(crate) offset: i32,
    pub(crate) page_height: i32,
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) links: Vec<ProjectedLink>,
    pub(crate) headings: Vec<ProjectedHeading>,
    pub(crate) image: Arc<Image>,
}

impl RemoteProjection {
    pub fn from_raster(raster: RemoteRaster, semantics: RemoteSemantics) -> Option<Self> {
        let RemoteRaster {
            css_width,
            css_height,
            scale,
            offset,
            page_height,
            width,
            height,
            rgb,
        } = raster;
        let RemoteSemantics {
            title,
            text,
            links,
            headings,
        } = semantics;
        let rect_in_view = |r: Rect| {
            r.x >= 0
                && r.y >= 0
                && r.w > 0
                && r.h > 0
                && r.x.checked_add(r.w).is_some_and(|x| x <= css_width)
                && r.y.checked_add(r.h).is_some_and(|y| y <= css_height)
        };
        if !(8..=4096).contains(&css_width)
            || !(8..=4096).contains(&css_height)
            || !(0.25..=8.0).contains(&scale)
            || !(1..=1_000_000).contains(&page_height)
            || !(0..=(page_height - css_height).max(0)).contains(&offset)
            || (width, height) != Surface::pixel_dimensions(css_width, css_height, scale)
            || width * height > 6_000_000
            || rgb.len() != width * height * 3
            || title.len() > 1024
            || text.len() > 16_384
            || links.len() > 192
            || headings.len() > 96
            || links.iter().any(|l| {
                !rect_in_view(l.rect) || l.label.len() > 1024 || l.destination.len() > 2048
            })
            || headings
                .iter()
                .any(|h| !rect_in_view(h.rect) || h.label.len() > 1024 || h.level == 0)
        {
            return None;
        }
        let image = Arc::new(Image {
            width,
            height,
            rgb,
            alpha: None,
        });
        Some(Self {
            css_width,
            css_height,
            scale,
            offset,
            page_height,
            title,
            text,
            links,
            headings,
            image,
        })
    }

    pub fn fits(&self, width: i32, height: i32, scale: f32, offset: i32) -> bool {
        self.css_width == width
            && self.css_height == height
            && self.scale == scale
            && self.offset == offset.clamp(0, (self.page_height - height).max(0))
    }
    pub fn cache_charge(&self) -> usize {
        self.image
            .rgb
            .len()
            .saturating_add(self.text.len())
            .saturating_add(
                self.links
                    .iter()
                    .map(|l| l.destination.len() + l.label.len() + 40)
                    .sum::<usize>(),
            )
            .saturating_add(
                self.headings
                    .iter()
                    .map(|h| h.label.len() + 32)
                    .sum::<usize>(),
            )
    }
    pub fn offset(&self) -> i32 {
        self.offset
    }
    pub fn page_height(&self) -> i32 {
        self.page_height
    }
    pub fn view_width(&self) -> i32 {
        self.css_width
    }
}
