//! The bounded local document session. This is not a web origin, sandbox or account container.
use crate::{
    assets_cache::Assets,
    dom::Document,
    layout::{layout_cached, DisclosureKey, Scene},
    resource::{self, Location},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

mod page_icon;
pub use page_icon::PageIcon;

pub struct Page {
    pub path: PathBuf,
    pub title: String,
    icon: Option<PageIcon>,
    instance: u64,
    disclosures: HashMap<usize, bool>,
    document: Document,
    assets: Assets,
}
impl Page {
    /// Explicit, bounded local <link rel="icon"> only. No fallback I/O or URLs.
    pub fn icon(&self) -> Option<&PageIcon> {
        self.icon.as_ref()
    }
    fn read(root: &Path, path: &Path) -> Result<Self, String> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        if !path.starts_with(root) || !resource::is_html(&path) || !path.is_file() {
            return Err("Expected HTML in the fixture directory".into());
        }
        let doc = Document::parse(&resource::text(&path, 2_000_000)?)?;
        let title = doc
            .nodes
            .iter()
            .position(|n| n.tag() == "title")
            .map(|i| doc.text(i).split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into()
            });
        let icon = page_icon::load(root, &path, &doc);
        let assets = Assets::new(root, &path);
        Ok(Self {
            path,
            title,
            icon,
            instance: crate::text_selection::epoch(),
            disclosures: HashMap::new(),
            document: doc,
            assets,
        })
    }
}
pub struct View {
    pub page: Page,
    pub root: PathBuf,
    current: Location,
    back: Vec<Location>,
    forward: Vec<Location>,
}
impl View {
    pub fn open(path: &Path) -> Result<Self, String> {
        let p = path.canonicalize().map_err(|e| e.to_string())?;
        let root = p.parent().ok_or("Missing directory")?.to_owned();
        Self::open_in(&root, &p)
    }
    /// Open a local document in an already trusted root. Relative paths use that
    /// root and absolute paths must also resolve below it.
    pub fn open_in(root: &Path, path: &Path) -> Result<Self, String> {
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        if !root.is_dir() {
            return Err("Expected a fixture directory".into());
        }
        let at = if path.is_absolute() {
            path.to_owned()
        } else {
            root.join(path)
        };
        let page = Page::read(&root, &at)?;
        let current = Location {
            path: page.path.clone(),
            fragment: None,
        };
        Ok(Self {
            page,
            root,
            current,
            back: vec![],
            forward: vec![],
        })
    }
    pub fn location(&self) -> &Location {
        &self.current
    }
    pub fn layout(&self, width: i32) -> Scene {
        self.layout_size(width, None)
    }
    pub fn layout_viewport(&self, width: i32, height: i32) -> Scene {
        self.layout_size(width, Some(height))
    }
    fn layout_size(&self, width: i32, height: Option<i32>) -> Scene {
        layout_cached(
            &self.page.document,
            width,
            height,
            &self.page.assets,
            self.page.instance,
            &self.page.disclosures,
        )
    }
    /// Toggle a disclosure in this one local page. No script, navigation or I/O.
    pub fn toggle_disclosure(&mut self, key: DisclosureKey) -> Result<bool, String> {
        if key.page != self.page.instance {
            return Err("Disclosure belongs to another page instance".into());
        }
        let node = self
            .page
            .document
            .nodes
            .get(key.node)
            .filter(|n| n.tag() == "details")
            .ok_or("Unknown disclosure")?;
        let on = self
            .page
            .disclosures
            .entry(key.node)
            .or_insert_with(|| node.attr("open").is_some());
        *on = !*on;
        Ok(*on)
    }
    fn visit(&mut self, mut next: Location) -> Result<Location, String> {
        // A fragment change does not reread or reparse the current document.
        if self.page.path != next.path {
            self.page = Page::read(&self.root, &next.path)?;
            next.path = self.page.path.clone();
        }
        Ok(std::mem::replace(&mut self.current, next))
    }
    pub fn follow(&mut self, href: &str) -> Result<(), String> {
        let next = resource::location(&self.root, &self.page.path, href)?;
        if next != self.current {
            let previous = self.visit(next)?;
            self.back.push(previous);
            self.forward.clear();
        }
        Ok(())
    }
    pub fn back(&mut self) -> Result<bool, String> {
        let Some(p) = self.back.last().cloned() else {
            return Ok(false);
        };
        let prev = self.visit(p)?;
        self.back.pop();
        self.forward.push(prev);
        Ok(true)
    }
    pub fn forward(&mut self) -> Result<bool, String> {
        let Some(p) = self.forward.last().cloned() else {
            return Ok(false);
        };
        let prev = self.visit(p)?;
        self.forward.pop();
        self.back.push(prev);
        Ok(true)
    }
    pub fn reload(&mut self) -> Result<(), String> {
        self.page = Page::read(&self.root, &self.current.path)?;
        self.current.path = self.page.path.clone();
        Ok(())
    }
}
