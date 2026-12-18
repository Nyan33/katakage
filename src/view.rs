//! The document session shared by the testable navigation state and the native preview.
use crate::{
    dom::Document,
    layout::{layout, Scene},
    resource,
};
use std::path::{Path, PathBuf};
pub struct Page {
    pub path: PathBuf,
    pub title: String,
    document: Document,
}
impl Page {
    fn read(root: &Path, path: PathBuf) -> Result<Self, String> {
        if !path.starts_with(root)
            || !matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("htm" | "html")
            )
        {
            return Err("Expected HTML in the fixture directory".into());
        }
        let doc = Document::parse(&resource::text(&path, 2_000_000)?)?;
        let title = doc
            .nodes
            .iter()
            .position(|n| n.tag() == "title")
            .map(|i| doc.text(i))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into()
            });
        Ok(Self {
            path,
            title,
            document: doc,
        })
    }
}
pub struct View {
    pub page: Page,
    pub root: PathBuf,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
}
impl View {
    pub fn open(path: &Path) -> Result<Self, String> {
        let p = path.canonicalize().map_err(|e| e.to_string())?;
        let root = p.parent().ok_or("Missing directory")?.to_owned();
        let page = Page::read(&root, p)?;
        Ok(Self {
            page,
            root,
            back: vec![],
            forward: vec![],
        })
    }
    pub fn layout(&self, width: i32) -> Scene {
        layout(&self.page.document, width, &self.root, &self.page.path)
    }
    pub fn follow(&mut self, href: &str) -> Result<(), String> {
        let p = resource::local(&self.root, &self.page.path, href)?;
        let next = Page::read(&self.root, p)?;
        if self.page.path != next.path {
            self.back.push(self.page.path.clone());
            self.forward.clear()
        }
        self.page = next;
        Ok(())
    }
    pub fn back(&mut self) -> Result<bool, String> {
        let Some(p) = self.back.last() else {
            return Ok(false);
        };
        let next = Page::read(&self.root, p.clone())?;
        self.back.pop();
        self.forward.push(self.page.path.clone());
        self.page = next;
        Ok(true)
    }
    pub fn forward(&mut self) -> Result<bool, String> {
        let Some(p) = self.forward.last() else {
            return Ok(false);
        };
        let next = Page::read(&self.root, p.clone())?;
        self.forward.pop();
        self.back.push(self.page.path.clone());
        self.page = next;
        Ok(true)
    }
    pub fn reload(&mut self) -> Result<(), String> {
        self.page = Page::read(&self.root, self.page.path.clone())?;
        Ok(())
    }
}
