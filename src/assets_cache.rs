//! Local static asset cache scoped to one parsed document, reset on reload.
//! There is no global CSS/image cache or web storage.
use crate::resource::{self, Image};
use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};
const MAX_VALUES: usize = 256;
const MAX_CSS_BYTES: usize = 1_048_576;
const MAX_IMAGES_BYTES: usize = 32 * 1024 * 1024;
pub(crate) struct Assets {
    root: PathBuf,
    page: PathBuf,
    styles: RefCell<Memo<str>>,
    images: RefCell<Memo<Image>>,
}
struct Memo<T: ?Sized> {
    written: usize,
    map: HashMap<String, Option<Rc<T>>>,
}
impl<T: ?Sized> Default for Memo<T> {
    fn default() -> Self {
        Self {
            written: 0,
            map: HashMap::new(),
        }
    }
}
impl Assets {
    pub(crate) fn new(root: &Path, page: &Path) -> Self {
        Self {
            root: root.to_owned(),
            page: page.to_owned(),
            styles: RefCell::default(),
            images: RefCell::default(),
        }
    }
    pub(crate) fn stylesheet(&self, href: &str) -> Option<Rc<str>> {
        let mut m = self.styles.borrow_mut();
        if let Some(value) = m.map.get(href) {
            return value.clone();
        }
        if m.map.len() >= MAX_VALUES {
            return None;
        }
        let source = resource::local(&self.root, &self.page, href)
            .ok()
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("css"))
            })
            .and_then(|p| {
                resource::text(
                    &p,
                    (MAX_CSS_BYTES.saturating_sub(m.written)).min(262144) as u64,
                )
                .ok()
            })
            .map(Rc::<str>::from);
        if let Some(src) = &source {
            m.written += src.len();
        }
        m.map.insert(href.into(), source.clone());
        source
    }
    pub(crate) fn image(&self, src: &str) -> Option<Rc<Image>> {
        let mut m = self.images.borrow_mut();
        if let Some(value) = m.map.get(src) {
            return value.clone();
        }
        if m.map.len() >= MAX_VALUES || m.written >= MAX_IMAGES_BYTES {
            return None;
        }
        let image = resource::local(&self.root, &self.page, src)
            .ok()
            .and_then(|p| Image::load(&p).ok())
            .filter(|p| {
                p.rgb.len() + p.alpha.as_ref().map_or(0, Vec::len)
                    <= MAX_IMAGES_BYTES.saturating_sub(m.written)
            })
            .map(Rc::new);
        if let Some(img) = &image {
            m.written += img.rgb.len() + img.alpha.as_ref().map_or(0, Vec::len);
        }
        m.map.insert(src.into(), image.clone());
        image
    }
}
