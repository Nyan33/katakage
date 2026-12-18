//! Shell state. An address proposed by a page or the address field never widens the fixture root.
use katakage::view::View;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{collections::BTreeSet, path::Component};

pub const NEW: &str = "katakage:newtab";
pub const LOCAL: &str = "katakage://local/";
pub const MAX_TABS: usize = 96;
pub type Id = u64;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    New,
    Document(PathBuf),
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tab {
    pub id: Id,
    pub workspace: Id,
    pub container: Id,
    pub title: String,
    pub scroll: i32,
    trail: Vec<Place>,
    cursor: usize,
}
impl Tab {
    pub fn place(&self) -> &Place {
        &self.trail[self.cursor]
    }
    pub fn address(&self) -> String {
        match self.place() {
            Place::New => String::new(),
            Place::Document(p) => format!("{}{}", LOCAL, p.to_string_lossy().replace('\\', "/")),
        }
    }
    pub fn can_back(&self) -> bool {
        self.cursor > 0
    }
    pub fn can_forward(&self) -> bool {
        self.cursor + 1 < self.trail.len()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Workspace {
    pub id: Id,
    pub name: String,
    pub active: Id,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Container {
    pub id: Id,
    pub name: String,
}
#[derive(Debug)]
pub struct Browser {
    pub workspaces: Vec<Workspace>,
    pub containers: Vec<Container>,
    pub tabs: Vec<Tab>,
    pub workspace: Id,
    pub bookmarks: Vec<(String, Place)>,
    root: PathBuf,
    entry: PathBuf,
    next: Id,
}
impl Browser {
    pub fn new(entry: &Path) -> Result<Self, String> {
        let view = View::open(entry)?;
        let mut b = Self {
            root: view.root,
            entry: view.page.path,
            workspaces: vec![Workspace {
                id: 0,
                name: "Personal".into(),
                active: 0,
            }],
            containers: vec![
                Container {
                    id: 0,
                    name: "Default".into(),
                },
                Container {
                    id: 1,
                    name: "Editorial".into(),
                },
            ],
            tabs: vec![],
            workspace: 0,
            bookmarks: vec![],
            next: 1,
        };
        b.new_tab(0)?;
        Ok(b)
    }
    pub fn workspace(&self) -> &Workspace {
        self.workspaces
            .iter()
            .find(|w| w.id == self.workspace)
            .unwrap()
    }
    pub fn active(&self) -> &Tab {
        let id = self.workspace().active;
        self.tabs.iter().find(|t| t.id == id).unwrap()
    }
    pub fn active_mut(&mut self) -> &mut Tab {
        let id = self.workspace().active;
        self.tabs.iter_mut().find(|t| t.id == id).unwrap()
    }
    pub fn new_tab(&mut self, container: Id) -> Result<Id, String> {
        if self.tabs.len() >= MAX_TABS {
            return Err("Close a tab before opening another.".into());
        }
        if !self.containers.iter().any(|c| c.id == container) {
            return Err("Unknown container.".into());
        }
        let id = self.next;
        self.next += 1;
        self.tabs.push(Tab {
            id,
            workspace: self.workspace,
            container,
            title: "New tab".into(),
            scroll: 0,
            trail: vec![Place::New],
            cursor: 0,
        });
        self.select(id)?;
        Ok(id)
    }
    pub fn select(&mut self, id: Id) -> Result<(), String> {
        if !self
            .tabs
            .iter()
            .any(|t| t.id == id && t.workspace == self.workspace)
        {
            return Err("Tab is outside this workspace.".into());
        }
        self.workspaces
            .iter_mut()
            .find(|w| w.id == self.workspace)
            .unwrap()
            .active = id;
        Ok(())
    }
    pub fn new_workspace(&mut self, name: &str) -> Result<Id, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            return Err("Give the workspace a name (1–40 characters).".into());
        }
        if self.workspaces.len() >= 24 || self.tabs.len() >= MAX_TABS {
            return Err("Workspace limit reached.".into());
        }
        let id = self.next;
        self.next += 1;
        self.workspaces.push(Workspace {
            id,
            name: name.into(),
            active: 0,
        });
        self.workspace = id;
        self.new_tab(0)?;
        Ok(id)
    }
    pub fn switch(&mut self, id: Id) -> Result<(), String> {
        if !self.workspaces.iter().any(|w| w.id == id) {
            return Err("Unknown workspace.".into());
        }
        self.workspace = id;
        Ok(())
    }
    pub fn close(&mut self, id: Id) -> Result<(), String> {
        let index = self
            .tabs
            .iter()
            .position(|t| t.id == id && t.workspace == self.workspace)
            .ok_or("Tab is outside this workspace.")?;
        let active = self.active().id;
        let scope = self.tabs[index].container;
        self.tabs.remove(index);
        if id == active {
            if let Some(next) = self
                .tabs
                .iter()
                .skip(index)
                .chain(self.tabs.iter().rev())
                .find(|t| t.workspace == self.workspace)
                .map(|t| t.id)
            {
                self.select(next)?
            } else {
                self.new_tab(scope)?;
            }
        }
        Ok(())
    }
    pub fn matches<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a Tab> + 'a {
        let q = query.to_lowercase();
        self.tabs.iter().filter(move |t| {
            t.workspace == self.workspace
                && (t.title.to_lowercase().contains(&q) || t.address().to_lowercase().contains(&q))
        })
    }
    fn resolve(&self, raw: &str, link: bool) -> Result<Place, String> {
        let s = raw.trim();
        if !link && s == NEW {
            return Ok(Place::New);
        }
        if s.is_empty() || s.len() > 2048 {
            return Err("Enter a local document name.".into());
        }
        let page = if link {
            match self.active().place() {
                Place::Document(p) => self.root.join(p),
                Place::New => self.entry.clone(),
            }
        } else {
            self.entry.clone()
        };
        let r = if link {
            s
        } else {
            s.strip_prefix(LOCAL).unwrap_or(s)
        };
        let p = katakage::resource::local(&self.root, &page, r).map_err(|_| {
            "Not a local page. This build opens HTML from the fixture folder only.".to_owned()
        })?;
        let rel = p
            .strip_prefix(&self.root)
            .map_err(|_| "Outside fixture folder.")?;
        Ok(Place::Document(rel.to_owned()))
    }
    pub fn load(&self, p: &Place) -> Result<Option<View>, String> {
        match p {
            Place::New => Ok(None),
            Place::Document(rel) => {
                let mut v = View::open(&self.entry)?;
                let s = rel
                    .to_str()
                    .ok_or("Cannot represent this local path.")?
                    .replace('\\', "/");
                v.follow(&s)?;
                Ok(Some(v))
            }
        }
    }
    pub fn go(&mut self, input: &str, link: bool) -> Result<Option<View>, String> {
        let p = self.resolve(input, link)?;
        self.open_place(p)
    }
    pub fn open_place(&mut self, p: Place) -> Result<Option<View>, String> {
        let v = self.load(&p)?;
        let t = self.active_mut();
        if t.place() != &p {
            t.trail.truncate(t.cursor + 1);
            if t.trail.len() == 200 {
                t.trail.remove(0);
            }
            t.trail.push(p);
            t.cursor = t.trail.len() - 1;
        }
        Self::update(t, v.as_ref());
        Ok(v)
    }
    fn update(t: &mut Tab, v: Option<&View>) {
        t.title = v
            .map(|v| v.page.title.chars().take(256).collect())
            .unwrap_or_else(|| "New tab".into());
        t.scroll = 0
    }
    pub fn travel(&mut self, direction: i32) -> Result<Option<View>, String> {
        let t = self.active();
        let n = (t.cursor as i32 + direction).clamp(0, t.trail.len() as i32 - 1) as usize;
        let v = self.load(&t.trail[n])?;
        let t = self.active_mut();
        t.cursor = n;
        Self::update(t, v.as_ref());
        Ok(v)
    }
    pub fn mount(&self) -> Result<Option<View>, String> {
        self.load(self.active().place())
    }
    pub fn marked(&self) -> bool {
        self.bookmarks
            .iter()
            .any(|(_, p)| p == self.active().place())
    }
    pub fn bookmark(&mut self) {
        let p = self.active().place().clone();
        if p == Place::New {
            return;
        }
        if let Some(i) = self.bookmarks.iter().position(|(_, b)| *b == p) {
            self.bookmarks.remove(i);
        } else if self.bookmarks.len() < 96 {
            self.bookmarks.push((self.active().title.clone(), p))
        }
    }
    pub fn other_container(&mut self, id: Id) -> Result<Option<View>, String> {
        let p = self.active().place().clone();
        let v = self.load(&p)?;
        self.new_tab(id)?;
        let t = self.active_mut();
        if p != Place::New {
            t.trail = vec![p];
            t.cursor = 0;
        }
        Self::update(t, v.as_ref());
        Ok(v)
    }
}
/// No cookies or account secrets: this is only chrome/session metadata for one local fixture root.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedSession {
    root: PathBuf,
    workspaces: Vec<Workspace>,
    tabs: Vec<Tab>,
    active_workspace: Id,
    bookmarks: Vec<(String, Place)>,
}
impl SavedSession {
    pub fn scope(&self) -> &Path {
        &self.root
    }
}
fn valid_place(p: &Place) -> bool {
    match p {
        Place::New => true,
        Place::Document(p) => {
            !p.as_os_str().is_empty()
                && p.as_os_str().len() <= 2048
                && p.components().all(|c| matches!(c, Component::Normal(_)))
                && matches!(p.extension().and_then(|e| e.to_str()), Some("html" | "htm"))
        }
    }
}
impl Browser {
    pub fn snapshot(&self) -> SavedSession {
        SavedSession {
            root: self.root.clone(),
            workspaces: self.workspaces.clone(),
            tabs: self.tabs.clone(),
            active_workspace: self.workspace,
            bookmarks: self.bookmarks.clone(),
        }
    }
    pub fn restore(&mut self, s: SavedSession) -> Result<(), String> {
        if s.root != self.root {
            return Err("The saved tabs belong to another fixture folder.".into());
        }
        if s.tabs.is_empty()
            || s.tabs.len() > MAX_TABS
            || s.workspaces.is_empty()
            || s.workspaces.len() > 24
            || s.bookmarks.len() > 96
        {
            return Err("Invalid local session size.".into());
        }
        let mut ids = BTreeSet::new();
        let ws: BTreeSet<_> = s.workspaces.iter().map(|w| w.id).collect();
        if !ws.contains(&s.active_workspace)
            || s.workspaces.iter().any(|w| {
                !ids.insert(w.id)
                    || w.id > 1_000_000_000
                    || w.name.trim().is_empty()
                    || w.name.chars().count() > 40
                    || !s
                        .tabs
                        .iter()
                        .any(|t| t.workspace == w.id && t.id == w.active)
            })
        {
            return Err("Invalid workspace or active tab.".into());
        }
        for t in &s.tabs {
            if !ids.insert(t.id)
                || t.id > 1_000_000_000
                || !ws.contains(&t.workspace)
                || !self.containers.iter().any(|c| c.id == t.container)
                || t.trail.is_empty()
                || t.trail.len() > 200
                || t.cursor >= t.trail.len()
                || t.title.chars().count() > 256
                || t.scroll < 0
                || !t.trail.iter().all(valid_place)
            {
                return Err("Invalid saved tab.".into());
            }
        }
        if s.bookmarks
            .iter()
            .any(|(label, p)| label.chars().count() > 256 || !valid_place(p))
        {
            return Err("Invalid bookmark.".into());
        }
        self.workspaces = s.workspaces;
        self.tabs = s.tabs;
        self.workspace = s.active_workspace;
        self.bookmarks = s.bookmarks;
        self.next = ids.last().copied().unwrap_or(0) + 1;
        Ok(())
    }
    pub fn cycle(&mut self, back: bool) -> Result<(), String> {
        let ids: Vec<_> = self.matches("").map(|t| t.id).collect();
        let n = ids
            .iter()
            .position(|v| *v == self.active().id)
            .ok_or("No active local tab")?;
        self.select(ids[(n + if back { ids.len() - 1 } else { 1 }) % ids.len()])
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn b() -> Browser {
        Browser::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/index.html"))
            .unwrap()
    }
    #[test]
    fn no_remote_or_outside_navigation() {
        let mut b = b();
        for s in [
            "https://example.com",
            "../README.md",
            "/etc/hosts",
            "study.html?q=abc",
        ] {
            assert!(b.go(s, false).is_err());
            assert_eq!(b.active().place(), &Place::New);
            assert!(!b.active().can_back());
        }
    }
    #[test]
    fn history_search_and_saved_favorite() {
        let mut b = b();
        b.go("index.html", false).unwrap();
        b.go("study.html", true).unwrap();
        b.bookmark();
        assert!(b.marked());
        b.travel(-1).unwrap();
        assert!(!b.marked());
        assert!(b.active().can_forward());
        b.travel(1).unwrap();
        assert!(b.marked());
        assert_eq!(b.matches("STUDY").count(), 1);
        b.new_tab(0).unwrap();
        assert_eq!(b.matches("STUDY").count(), 1);
        assert!(!b.active().can_back());
    }
    #[test]
    fn workspace_and_container_independent() {
        let mut b = b();
        let old = b.active().id;
        b.go("index.html", false).unwrap();
        b.other_container(1).unwrap();
        let copied = b.active().id;
        assert_ne!(old, copied);
        assert_eq!(b.active().container, 1);
        assert_eq!(b.tabs[0].container, 0);
        let w = b.new_workspace("Studio").unwrap();
        assert_eq!(b.matches("").count(), 1);
        assert!(b.select(old).is_err());
        b.switch(0).unwrap();
        assert_eq!(b.active().id, copied);
        b.close(copied).unwrap();
        assert_eq!(b.active().id, old);
        b.switch(w).unwrap();
        let only = b.active().id;
        b.close(only).unwrap();
        assert_ne!(only, b.active().id);
    }
}
