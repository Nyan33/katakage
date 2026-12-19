//! Shell state. An address proposed by a page or the address field never widens the fixture root.
use katakage::view::View;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{collections::BTreeSet, path::Component};

pub const NEW: &str = "katakage:newtab";
pub const LOCAL: &str = "katakage://local/";
pub const TIC_TAC_TOE: &str = "katakage://tictactoe";
pub const MAX_TABS: usize = 96;
pub type Id = u64;
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    New,
    TicTacToe,
    #[cfg(feature = "https-lab")]
    #[serde(skip)]
    Web(String),
    Document(PathBuf),
    Fragment(PathBuf, String),
}
#[cfg(feature = "https-lab")]
pub(super) fn web_document_key(s: &str) -> &str {
    s.split_once('#').map_or(s, |(url, _)| url)
}
#[cfg(feature = "https-lab")]
#[derive(Clone)]
pub(super) struct WebHistory {
    from: usize,
    to: usize,
    pub(super) address: String,
    pub(super) scroll: Option<i32>,
}

#[cfg(feature = "https-lab")]
fn bounded_web_cache_prefix(charges: impl IntoIterator<Item = usize>) -> usize {
    const CACHE_CHARGE_LIMIT: usize = 24 * 1024 * 1024;
    let mut running = 0usize;
    let mut keep = 0;
    for charge in charges.into_iter().take(8) {
        running = running.saturating_add(charge);
        if keep > 0 && running > CACHE_CHARGE_LIMIT {
            break;
        }
        keep += 1;
    }
    keep
}

#[cfg(all(test, feature = "https-lab"))]
#[test]
fn web_cache_is_bounded_by_count_and_estimated_weight() {
    let mb = 1024 * 1024;
    assert_eq!(bounded_web_cache_prefix([8 * mb, 8 * mb, 8 * mb, mb]), 3);
    assert_eq!(bounded_web_cache_prefix([mb; 30]), 8);
    assert_eq!(bounded_web_cache_prefix([2 * mb, 3 * mb]), 2);
    assert_eq!(bounded_web_cache_prefix([]), 0);
    // The current article is retained alone even if it occupies the budget.
    assert_eq!(bounded_web_cache_prefix([usize::MAX, 10]), 1);
}
fn encode_component(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
            out.push(c)
        } else {
            let mut utf8 = [0; 4];
            for byte in c.encode_utf8(&mut utf8).as_bytes() {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}
impl Place {
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Document(p) | Self::Fragment(p, _) => Some(p.as_path()),
            _ => None,
        }
    }
    pub fn fragment(&self) -> Option<&str> {
        if let Some(address) = self.web_address() {
            return address.split_once('#').map(|(_, f)| f);
        }
        match self {
            Self::Fragment(_, f) => Some(f.as_str()),
            _ => None,
        }
    }
    pub fn web_address(&self) -> Option<&str> {
        #[cfg(feature = "https-lab")]
        if let Self::Web(url) = self {
            return Some(url);
        }
        None
    }
    pub fn address(&self) -> String {
        if let Some(web) = self.web_address() {
            return web.to_owned();
        }
        if self == &Self::TicTacToe {
            return TIC_TAC_TOE.into();
        }
        let Some(p) = self.path() else {
            return String::new();
        };
        let path = p
            .components()
            .filter_map(|c| match c {
                Component::Normal(n) => Some(encode_component(&n.to_string_lossy())),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/");
        let hash = self
            .fragment()
            .map(|f| format!("#{}", encode_component(f)))
            .unwrap_or_default();
        format!("{LOCAL}{path}{hash}")
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tab {
    pub id: Id,
    pub workspace: Id,
    pub container: Id,
    pub title: String,
    #[serde(default)]
    pub pinned: bool,
    pub scroll: i32,
    trail: Vec<Place>,
    #[serde(default)]
    offsets: Vec<Option<i32>>,
    cursor: usize,
}
impl Tab {
    fn without_web_history(&self) -> Self {
        let mut tab = self.clone();
        if self.trail.iter().all(|p| p.web_address().is_none()) {
            return tab;
        }
        tab.trail.clear();
        tab.offsets.clear();
        for (i, place) in self.trail.iter().enumerate() {
            if place.web_address().is_some() {
                if i == self.cursor {
                    tab.title = "New tab".into();
                    tab.scroll = 0;
                    tab.cursor = tab.trail.len();
                    tab.trail.push(Place::New);
                    tab.offsets.push(None);
                }
            } else {
                if i == self.cursor {
                    tab.cursor = tab.trail.len();
                }
                tab.trail.push(place.clone());
                tab.offsets.push(self.offsets.get(i).copied().flatten());
            }
        }
        tab
    }
    pub fn place(&self) -> &Place {
        &self.trail[self.cursor]
    }
    pub fn address(&self) -> String {
        self.place().address()
    }
    pub fn stored_scroll(&self) -> Option<i32> {
        self.offsets.get(self.cursor).copied().flatten()
    }
    pub fn set_scroll(&mut self, v: i32) {
        self.scroll = v.max(0);
        if let Some(slot) = self.offsets.get_mut(self.cursor) {
            *slot = Some(self.scroll);
        }
    }
    pub fn can_back(&self) -> bool {
        self.cursor > 0
    }
    fn travel_index(&self, delta: i32) -> usize {
        (self.cursor as i32 + delta).clamp(0, self.trail.len() as i32 - 1) as usize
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
fn initial_containers() -> Vec<Container> {
    vec![
        Container {
            id: 0,
            name: "Default".into(),
        },
        Container {
            id: 1,
            name: "Editorial".into(),
        },
    ]
}
fn name_ok(s: &str) -> bool {
    !s.trim().is_empty() && s.chars().count() <= 40 && !s.chars().any(|c| c.is_control())
}
/// Registration is local to one explicitly chosen root. An isolated app gets a
/// distinct container ID, but this preview has no HTTP sessions or account cookies.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledApp {
    pub id: Id,
    pub name: String,
    pub launch: Place,
    /// None means an isolated app-local space, not a browser container ID.
    /// No account, storage or session transfer exists in the fixture runtime.
    pub shared_container: Option<Id>,
}
#[derive(Debug)]
struct Closed {
    tab: Tab,
    index: usize,
    placeholder: Option<Id>,
}
#[derive(Debug)]
pub struct Browser {
    closed: std::collections::VecDeque<Closed>,
    #[cfg(feature = "https-lab")]
    web_documents:
        std::collections::VecDeque<(Id, String, std::sync::Arc<super::lab_transport::Article>)>,
    #[cfg(feature = "https-lab")]
    active_only_web: Option<(Id, Id, std::sync::Arc<super::lab_transport::Article>)>,
    pub workspaces: Vec<Workspace>,
    pub containers: Vec<Container>,
    pub tabs: Vec<Tab>,
    pub workspace: Id,
    pub bookmarks: Vec<(String, Place)>,
    pub apps: Vec<InstalledApp>,
    root: PathBuf,
    chooser_spellings: Vec<PathBuf>,
    entry: PathBuf,
    next: Id,
}
impl Browser {
    pub fn new(entry: &Path) -> Result<Self, String> {
        let view = View::open(entry)?;
        let root = view.local_root().ok_or("No fixture root.")?;
        let spellings = trusted_chooser_spellings(entry, root);
        Self::blank(
            root.to_owned(),
            view.local_path().ok_or("No fixture path.")?.to_owned(),
            spellings,
        )
    }
    /// Only the explicit, parented system folder chooser calls this constructor.
    /// No scan, index lookup or document load happens when selecting a folder.
    pub fn from_selected_folder(folder: &Path) -> Result<Self, String> {
        use std::path::Component;
        if !folder.is_absolute()
            || folder
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            return Err("Choose an absolute local project folder.".into());
        }
        #[cfg(windows)]
        if !matches!(folder.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
        {
            return Err("Choose a local project folder, not a network or device path.".into());
        }
        let root = folder
            .canonicalize()
            .map_err(|_| "This folder is no longer available.")?;
        if !root.is_dir() || root.parent().is_none() {
            return Err("Choose a project folder, not a file or an entire drive.".into());
        }
        #[cfg(windows)]
        if !matches!(root.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
        {
            return Err("The selected folder does not resolve to a local drive.".into());
        }
        let spellings = trusted_chooser_spellings(&folder.join("index.html"), &root);
        let reference_base = root.join("index.html");
        Self::blank(root, reference_base, spellings)
    }
    fn blank(
        root: PathBuf,
        entry: PathBuf,
        chooser_spellings: Vec<PathBuf>,
    ) -> Result<Self, String> {
        let mut b = Self {
            chooser_spellings,
            #[cfg(feature = "https-lab")]
            web_documents: Default::default(),
            #[cfg(feature = "https-lab")]
            active_only_web: None,
            root,
            entry,
            workspaces: vec![Workspace {
                id: 0,
                name: "Personal".into(),
                active: 0,
            }],
            containers: initial_containers(),
            tabs: vec![],
            closed: Default::default(),
            workspace: 0,
            bookmarks: vec![],
            apps: vec![],
            next: 1,
        };
        b.new_tab(0)?;
        Ok(b)
    }
    pub fn document_root(&self) -> &Path {
        &self.root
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
            pinned: false,
            scroll: 0,
            trail: vec![Place::New],
            offsets: vec![Some(0)],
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
        if !name_ok(name) {
            return Err("Give the workspace a name (1–40 characters).".into());
        }
        if self
            .workspaces
            .iter()
            .any(|w| w.name.to_lowercase() == name.to_lowercase())
        {
            return Err("A workspace already has that name.".into());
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
    pub fn new_container_copy(&mut self, name: &str) -> Result<Option<View>, String> {
        let name = name.trim();
        if !name_ok(name) {
            return Err("Give the container a name (1–40 characters).".into());
        }
        if self.containers.len() >= 24 {
            return Err("This local session already has 24 containers.".into());
        }
        if self
            .containers
            .iter()
            .any(|c| c.name.to_lowercase() == name.to_lowercase())
        {
            return Err("A container already has that name.".into());
        }
        if self.tabs.len() >= MAX_TABS {
            return Err("Close a tab before opening another.".into());
        }
        let id = self.containers.iter().map(|x| x.id).max().unwrap_or(0) + 1;
        self.containers.push(Container {
            id,
            name: name.into(),
        });
        let r = self.other_container(id);
        if r.is_err() {
            self.containers.pop();
        }
        r
    }
    /// Rehome an existing tab, not a new navigation. The source group remains valid even when it
    /// contained only this tab; its replacement is a fresh local new tab, not a copy of history.
    pub fn move_active(&mut self, target: Id) -> Result<(), String> {
        let source = self.workspace;
        if !self.workspaces.iter().any(|w| w.id == target) {
            return Err("Unknown workspace.".into());
        }
        if target == source {
            return Ok(());
        }
        let moved = self.active().id;
        let alternate = self
            .tabs
            .iter()
            .find(|t| t.workspace == source && t.id != moved)
            .map(|t| t.id);
        if let Some(other) = alternate {
            self.select(other)?;
        } else {
            self.new_tab(0)?;
        }
        self.tabs
            .iter_mut()
            .find(|t| t.id == moved)
            .unwrap()
            .workspace = target;
        self.switch(target)?;
        self.select(moved)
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
        let ordered: Vec<_> = self.matches("").map(|t| t.id).collect();
        let pos = ordered.iter().position(|v| *v == id).unwrap();
        let alternate = ordered
            .get(pos + 1)
            .or_else(|| pos.checked_sub(1).and_then(|n| ordered.get(n)))
            .copied();
        let closed = self.tabs.remove(index);
        let mut placeholder = None;
        if id == active {
            if let Some(next) = alternate {
                self.select(next)?;
            } else {
                placeholder = Some(self.new_tab(scope)?);
            }
        }
        self.closed.push_front(Closed {
            tab: closed,
            index,
            placeholder,
        });
        self.closed.truncate(20);
        Ok(())
    }
    pub fn can_reopen(&self) -> bool {
        self.closed
            .iter()
            .any(|c| c.tab.workspace == self.workspace)
    }
    pub fn reopen(&mut self) -> Result<bool, String> {
        let Some(i) = self
            .closed
            .iter()
            .position(|c| c.tab.workspace == self.workspace)
        else {
            return Ok(false);
        };
        let replacement = self.closed[i].placeholder.and_then(|id| {
            self.tabs.iter().position(|t| {
                t.id == id && t.workspace == self.workspace && !t.pinned && t.trail == [Place::New]
            })
        });
        if replacement.is_none() && self.tabs.len() >= MAX_TABS {
            return Err("Close a tab before restoring another.".into());
        }
        let Closed { tab, index, .. } = self.closed.remove(i).unwrap();
        if let Some(i) = replacement {
            self.tabs.remove(i);
        }
        let id = tab.id;
        self.tabs.insert(index.min(self.tabs.len()), tab);
        self.select(id)?;
        Ok(true)
    }
    /// Validate and load first: a broken/external href must not create even an empty tab.
    pub fn link_in_background(&mut self, href: &str) -> Result<Id, String> {
        let place = self.resolve(href, true)?;
        let view = self.load(&place)?;
        let current = self.active().id;
        let scope = self.active().container;
        let id = self.new_tab(scope)?;
        let tab = self.active_mut();
        tab.trail = vec![place];
        tab.offsets = vec![None];
        tab.cursor = 0;
        Self::update(tab, view.as_ref());
        self.select(current)?;
        Ok(id)
    }
    pub fn toggle_pin(&mut self, id: Id) -> Result<(), String> {
        let t = self
            .tabs
            .iter_mut()
            .find(|t| t.workspace == self.workspace && t.id == id)
            .ok_or("Tab is outside this workspace.")?;
        t.pinned = !t.pinned;
        Ok(())
    }
    pub fn matches<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a Tab> + 'a {
        let q = query.to_lowercase();
        let mut rows: Vec<_> = self
            .tabs
            .iter()
            .filter(|t| {
                t.workspace == self.workspace
                    && (q.is_empty()
                        || t.title.to_lowercase().contains(&q)
                        || t.address().to_lowercase().contains(&q))
            })
            .collect();
        rows.sort_by_key(|t| !t.pinned);
        rows.into_iter()
    }
    fn resolve(&self, raw: &str, link: bool) -> Result<Place, String> {
        // Every entry to the local resolver, including background-tab
        // navigation, requires a local document or explicit browser UI action.
        if link && self.active().place().web_address().is_some() {
            return Err("Web links require an approved HTTPS origin, never a local file.".into());
        }
        let s = raw.trim();
        if !link {
            match s {
                NEW => return Ok(Place::New),
                TIC_TAC_TOE => return Ok(Place::TicTacToe),
                _ => {}
            }
        }
        if s.is_empty() || s.len() > 2048 {
            return Err("Enter a local document name.".into());
        }
        let page = if link || s.starts_with('#') {
            self.active()
                .place()
                .path()
                .map(|p| self.root.join(p))
                .unwrap_or_else(|| self.entry.clone())
        } else {
            self.entry.clone()
        };
        let r = if link {
            s
        } else {
            s.strip_prefix(LOCAL).unwrap_or(s)
        };
        let location = katakage::resource::location(&self.root, &page, r).map_err(|_| {
            "Not a local page. This build opens HTML from the fixture folder only.".to_owned()
        })?;
        let rel = location
            .path
            .strip_prefix(&self.root)
            .map_err(|_| "Outside fixture folder.")?
            .to_owned();
        if !katakage::resource::is_html(&rel) {
            return Err("Choose an HTML document in this fixture folder.".into());
        }
        Ok(match location.fragment {
            Some(f) => Place::Fragment(rel, f),
            None => Place::Document(rel),
        })
    }
    #[cfg(feature = "https-lab")]
    pub(crate) fn web_link_base(&self, address: &str) -> Option<&str> {
        self.web_article(address).map(|a| a.link_base.as_str())
    }
    #[cfg(all(feature = "https-lab", target_os = "linux"))]
    pub(super) fn cached_isolated(&self, address: &str) -> Option<super::lab_transport::Article> {
        let current = self.web_article(address)?;
        current.isolated_parts()?;
        let mut current = current.clone();
        let packet_url = url::Url::parse(address).ok()?;
        current.url = packet_url;
        Some(current)
    }
    #[cfg(feature = "https-lab")]
    pub(crate) fn has_web_document(&self, address: &str) -> bool {
        self.web_article(address).is_some()
    }
    #[cfg(feature = "https-lab")]
    pub(super) fn prune_active_only_web(&mut self) {
        let Some((id, scope, article)) = &self.active_only_web else {
            return;
        };
        let tab = self.active();
        if tab.id != *id
            || tab.container != *scope
            || tab.place().web_address().is_none_or(|address| {
                web_document_key(address) != web_document_key(article.url.as_str())
            })
        {
            self.active_only_web = None;
        }
    }
    #[cfg(feature = "https-lab")]
    fn web_article(&self, address: &str) -> Option<&super::lab_transport::Article> {
        let key = web_document_key(address);
        let tab = self.active();
        if let Some((id, scope, article)) = &self.active_only_web {
            if tab.id == *id
                && tab.container == *scope
                && tab
                    .place()
                    .web_address()
                    .is_some_and(|active| web_document_key(active) == key)
                && web_document_key(article.url.as_str()) == key
            {
                return Some(article);
            }
        }
        self.web_documents
            .iter()
            .find(|(scope, saved, _)| *scope == tab.container && saved == key)
            .map(|(_, _, article)| article.as_ref())
    }
    #[cfg(feature = "https-lab")]
    pub(super) fn uncached_active_web(&self) -> Option<WebHistory> {
        let t = self.active();
        let address = t.place().web_address()?;
        if self.has_web_document(address) {
            return None;
        }
        Some(WebHistory {
            from: t.cursor,
            to: t.cursor,
            address: address.to_owned(),
            scroll: t.stored_scroll(),
        })
    }

    #[cfg(feature = "https-lab")]
    pub(super) fn web_history(&self, delta: i32) -> Option<WebHistory> {
        let t = self.active();
        let to = t.travel_index(delta);
        let address = t.trail[to].web_address()?;
        if to == t.cursor {
            return None;
        }
        Some(WebHistory {
            from: t.cursor,
            to,
            address: address.to_owned(),
            scroll: t.offsets.get(to).copied().flatten(),
        })
    }

    // Even an in-memory page may need expensive CSS and text layout.
    // These are estimates for choosing an execution lane, not resource caps.
    #[cfg(feature = "https-lab")]
    pub(super) fn retained_article_for_background(
        &self,
        target: &url::Url,
    ) -> Option<super::lab_transport::Article> {
        let address = target.as_str();
        let same_document = self
            .active()
            .place()
            .web_address()
            .is_some_and(|p| web_document_key(p) == web_document_key(address));
        let cached = self.web_article(address)?;
        if cached.no_store
            || same_document
            || (cached.source_bytes() < 32 * 1024 && cached.cache_charge() < 256 * 1024)
        {
            return None;
        }
        let mut article = cached.clone();
        article.url = target.clone();
        Some(article)
    }

    #[cfg(feature = "https-lab")]
    pub(crate) fn open_web_with_view(
        &mut self,
        article: super::lab_transport::Article,
        view: View,
        history: Option<&WebHistory>,
    ) -> Result<View, String> {
        use std::sync::Arc;
        let t = self.active();
        if let Some(step) = history {
            if t.cursor != step.from
                || t.trail.get(step.to).and_then(Place::web_address) != Some(&step.address)
            {
                return Err("The previous page changed before its response arrived.".into());
            }
        }
        let container = t.container;
        let tab_id = t.id;
        let address = article.url.as_str().to_owned();
        let key = web_document_key(&address).to_owned();
        self.web_documents
            .retain(|(id, saved, _)| *id != container || *saved != key);
        self.active_only_web = None;
        if article.no_store {
            self.active_only_web = Some((tab_id, container, Arc::new(article)));
        } else {
            self.web_documents
                .push_front((container, key, Arc::new(article)));
            let keep = bounded_web_cache_prefix(
                self.web_documents.iter().map(|(_, _, a)| a.cache_charge()),
            );
            self.web_documents.truncate(keep);
        }
        let place = Place::Web(address);
        if let Some(step) = history {
            let t = self.active_mut();
            t.set_scroll(t.scroll);
            t.cursor = step.to;
            if t.trail[t.cursor] != place {
                t.trail[t.cursor] = place;
                t.offsets[t.cursor] = None;
            }
            Self::update(t, Some(&view));
        } else {
            self.commit_place(place, Some(&view));
        }
        Ok(view)
    }
    pub fn load(&self, p: &Place) -> Result<Option<View>, String> {
        #[cfg(feature = "https-lab")]
        if let Place::Web(address) = p {
            let a = self
                .web_article(address)
                .ok_or("This lab page is no longer in memory. Enter its HTTPS address again.")?;
            return Ok(Some(a.view()));
        }
        let Some(path) = p.path() else {
            return Ok(None);
        };
        let mut v = View::open_in(&self.root, path)?;
        if let Some(f) = p.fragment() {
            v.follow(&format!("#{}", encode_component(f)))?;
        }
        Ok(Some(v))
    }
    pub fn go(&mut self, input: &str, link: bool) -> Result<Option<View>, String> {
        let p = self.resolve(input, link)?;
        self.open_place(p)
    }
    pub fn open_place(&mut self, p: Place) -> Result<Option<View>, String> {
        let v = self.load(&p)?;
        self.commit_place(p, v.as_ref());
        Ok(v)
    }
    fn commit_place(&mut self, p: Place, v: Option<&View>) {
        let t = self.active_mut();
        if t.place() != &p {
            t.set_scroll(t.scroll);
            t.offsets.truncate(t.cursor + 1);
            t.trail.truncate(t.cursor + 1);
            if t.trail.len() == 200 {
                t.trail.remove(0);
                t.offsets.remove(0);
            }
            t.trail.push(p);
            t.offsets.push(None);
            t.cursor = t.trail.len() - 1;
        }
        Self::update(t, v);
    }
    fn update(t: &mut Tab, v: Option<&View>) {
        t.title = v
            .map(|v| v.page.title.chars().take(256).collect())
            .unwrap_or_else(|| match t.place() {
                Place::TicTacToe => "Tic-tac-toe".into(),
                _ => "New tab".into(),
            });
        t.scroll = t.stored_scroll().unwrap_or(0);
    }
    pub fn travel(&mut self, direction: i32) -> Result<Option<View>, String> {
        let t = self.active();
        let n = t.travel_index(direction);
        let v = self.load(&t.trail[n])?;
        let t = self.active_mut();
        t.set_scroll(t.scroll);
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
        if p.path().is_none() {
            return;
        }
        if let Some(i) = self.bookmarks.iter().position(|(_, b)| *b == p) {
            self.bookmarks.remove(i);
        } else if self.bookmarks.len() < 96 {
            self.bookmarks.push((self.active().title.clone(), p))
        }
    }
    pub fn other_container(&mut self, id: Id) -> Result<Option<View>, String> {
        let active = self.active().place();
        let p = if active.web_address().is_some() {
            Place::New
        } else {
            active.clone()
        };
        let v = self.load(&p)?;
        self.new_tab(id)?;
        let t = self.active_mut();
        if p != Place::New {
            t.trail = vec![p];
            t.offsets = vec![None];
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
    #[serde(default = "initial_containers")]
    containers: Vec<Container>,
    workspaces: Vec<Workspace>,
    tabs: Vec<Tab>,
    active_workspace: Id,
    bookmarks: Vec<(String, Place)>,
    #[serde(default)]
    apps: Vec<InstalledApp>,
}
impl SavedSession {
    pub fn scope(&self) -> &Path {
        &self.root
    }
}
fn valid_place(p: &Place) -> bool {
    if p.web_address().is_some() {
        return false;
    }
    if let Some(fragment) = p.fragment() {
        if fragment.len() > 2048 || fragment.chars().any(|c| c.is_control()) {
            return false;
        }
    }
    p.path().map_or(true, |p| {
        !p.as_os_str().is_empty()
            && p.as_os_str().len() <= 2048
            && p.components().all(|c| matches!(c, Component::Normal(_)))
            && katakage::resource::is_html(p)
    })
}
impl Browser {
    pub fn install_local_app(&mut self, name: &str, dedicated: bool) -> Result<Id, String> {
        let name = name.trim();
        let launch = self.active().place().clone();
        if !name_ok(name) || launch.path().is_none() || !valid_place(&launch) {
            return Err("Open a local page and give the app a name (1–40 characters).".into());
        }
        // Never install a stale or missing page. The loader rechecks root scope.
        self.load(&launch)?
            .ok_or("This local page is unavailable.")?;
        let shared_container = (!dedicated).then_some(self.active().container);
        if let Some(app) = self.apps.iter().find(|a| {
            a.name == name && a.launch == launch && a.shared_container == shared_container
        }) {
            return Ok(app.id);
        }
        if self.apps.len() >= 48 {
            return Err("Remove a local app before adding another.".into());
        }
        let id = (1..=49)
            .find(|id| self.apps.iter().all(|a| a.id != *id))
            .ok_or("No available app ID.")?;
        self.apps.push(InstalledApp {
            id,
            name: name.into(),
            launch,
            shared_container,
        });
        Ok(id)
    }
    pub fn launch_local_app(&self, id: Id) -> Result<(InstalledApp, Browser, View), String> {
        let registration = self
            .apps
            .iter()
            .find(|a| a.id == id)
            .ok_or("Unknown local app.")?
            .clone();
        if self.root.canonicalize().ok().as_deref() != Some(&self.root) {
            return Err("Reopen the original local folder.".into());
        }
        // No new authority: copy the parent's already chosen scope, never derive a root
        // from a profile claim, a manifest field, a typed address, or a link.
        let mut b = Self::blank(
            self.root.clone(),
            self.entry.clone(),
            self.chooser_spellings.clone(),
        )?;
        let container = if let Some(id) = registration.shared_container {
            self.containers
                .iter()
                .find(|c| c.id == id)
                .ok_or("The app container no longer exists.")?
                .clone()
        } else {
            Container {
                id: 0,
                name: "App-only".into(),
            }
        };
        let cid = container.id;
        b.containers = vec![container];
        b.active_mut().container = cid;
        let view = b
            .open_place(registration.launch.clone())?
            .ok_or("The app page no longer exists.")?;
        let tab = b.active_mut();
        tab.trail = vec![registration.launch.clone()];
        tab.offsets = vec![None];
        tab.cursor = 0;
        Ok((registration, b, view))
    }
    pub fn remove_local_app(&mut self, id: Id) -> Result<(), String> {
        let i = self
            .apps
            .iter()
            .position(|a| a.id == id)
            .ok_or("Unknown local app.")?;
        // Never delete source documents, container identities or tabs on uninstall.
        self.apps.remove(i);
        Ok(())
    }
    pub fn snapshot(&self) -> SavedSession {
        SavedSession {
            root: self.root.clone(),
            containers: self.containers.clone(),
            workspaces: self.workspaces.clone(),
            tabs: self.tabs.iter().map(Tab::without_web_history).collect(),
            active_workspace: self.workspace,
            bookmarks: self.bookmarks.clone(),
            apps: self.apps.clone(),
        }
    }
    pub fn restore(&mut self, mut s: SavedSession) -> Result<(), String> {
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
        let mut contexts = BTreeSet::new();
        let mut names = BTreeSet::new();
        if s.containers.is_empty()
            || s.containers.len() > 24
            || s.containers.iter().any(|c| {
                !name_ok(&c.name)
                    || c.id > 1_000_000_000
                    || !contexts.insert(c.id)
                    || !names.insert(c.name.to_lowercase())
            })
            || !contexts.contains(&0)
        {
            return Err("Invalid local container list.".into());
        }
        let mut ids = BTreeSet::new();
        let ws: BTreeSet<_> = s.workspaces.iter().map(|w| w.id).collect();
        if !ws.contains(&s.active_workspace)
            || s.workspaces.iter().any(|w| {
                !ids.insert(w.id)
                    || w.id > 1_000_000_000
                    || !name_ok(&w.name)
                    || !s
                        .tabs
                        .iter()
                        .any(|t| t.workspace == w.id && t.id == w.active)
            })
        {
            return Err("Invalid workspace or active tab.".into());
        }
        for t in &mut s.tabs {
            if t.offsets.is_empty() && t.trail.len() <= 200 && t.cursor < t.trail.len() {
                t.offsets = vec![None; t.trail.len()];
                t.offsets[t.cursor] = Some(t.scroll);
            }
            if t.offsets.len() != t.trail.len()
                || t.offsets.iter().flatten().any(|&v| v < 0)
                || !ids.insert(t.id)
                || t.id > 1_000_000_000
                || !ws.contains(&t.workspace)
                || !contexts.contains(&t.container)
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
        let mut app_ids = BTreeSet::new();
        if s.apps.len() > 48
            || s.apps.iter().any(|a| {
                a.id == 0
                    || a.id > 1_000_000_000
                    || !app_ids.insert(a.id)
                    || !name_ok(&a.name)
                    || a.launch.path().is_none()
                    || !valid_place(&a.launch)
                    || a.shared_container.is_some_and(|id| !contexts.contains(&id))
            })
        {
            return Err("Invalid installed local app.".into());
        }
        self.apps = s.apps;
        self.containers = s.containers;
        self.closed.clear();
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

    #[test]
    fn only_the_native_game_route_saves_history_not_files_or_apps() {
        let mut browser = b();
        assert_eq!(browser.active().place(), &Place::New);
        assert!(browser.go(TIC_TAC_TOE, true).is_err());
        assert!(browser.go("katakage://tictactoe/history", false).is_err());
        assert!(browser.go("https://example.invalid", false).is_err());
        assert!(!browser.active().can_back());
        assert!(browser.go(TIC_TAC_TOE, false).unwrap().is_none());
        assert_eq!(browser.active().title, "Tic-tac-toe");
        assert_eq!(browser.active().address(), TIC_TAC_TOE);
        assert!(!browser.active().can_forward());
        assert!(browser.active().place().path().is_none());
        browser.bookmark();
        assert!(browser.bookmarks.is_empty());
        assert!(browser.install_local_app("Invalid app", false).is_err());
        let serialized = serde_json::to_string(&browser.snapshot()).unwrap();
        let mut restored = b();
        restored
            .restore(serde_json::from_str(&serialized).unwrap())
            .unwrap();
        assert_eq!(restored.active().address(), TIC_TAC_TOE);
        assert!(restored.travel(-1).unwrap().is_none());
        assert_eq!(restored.active().place(), &Place::New);
        assert!(restored.travel(1).unwrap().is_none());
        assert_eq!(restored.active().place(), &Place::TicTacToe);
        assert!(restored.go(NEW, false).unwrap().is_none());
        assert!(!restored.active().can_forward());
    }

    fn b() -> Browser {
        Browser::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/index.html"))
            .unwrap()
    }
    #[test]
    fn app_registration_validates_local_document_and_separates_identity() {
        let mut b = b();
        assert!(b.install_local_app("Missing", true).is_err());
        let index = Place::Document("index.html".into());
        b.open_place(index.clone()).unwrap();
        let initial_tab = b.active().id;
        assert!(b.install_local_app("", false).is_err());
        assert!(b.install_local_app("too\nlong", false).is_err());
        let shared = b.install_local_app(" Reading ", false).unwrap();
        let isolated = b.install_local_app("Reading", true).unwrap();
        assert_ne!(shared, isolated);
        assert_eq!(b.install_local_app("Reading", true).unwrap(), isolated);
        assert_eq!(b.apps[0].shared_container, Some(0));
        assert_eq!(b.apps[1].shared_container, None);
        assert_eq!(b.apps[0].name, "Reading");
        assert_eq!(b.active().id, initial_tab);
        assert_eq!(b.containers.len(), 2);
        let (shared_app, shared_browser, _) = b.launch_local_app(shared).unwrap();
        assert_eq!(shared_app.shared_container, Some(0));
        assert_eq!(shared_browser.containers[0].name, "Default");
        let (isolated_app, mut child, _) = b.launch_local_app(isolated).unwrap();
        assert_eq!(isolated_app.shared_container, None);
        assert_eq!(child.containers[0].name, "App-only");
        assert!(!child.active().can_back());
        assert_eq!(child.document_root(), b.document_root());
        assert_eq!(child.tabs.len(), 1);
        assert!(child.apps.is_empty());
        assert!(child.go("https://example.test", true).is_err());
        assert_eq!(b.active().id, initial_tab);
        let snap = b.snapshot();
        let mut other =
            Browser::from_selected_folder(&b.root.parent().unwrap().canonicalize().unwrap())
                .unwrap();
        assert!(other.restore(snap.clone()).is_err());
        assert!(other.apps.is_empty());
        b.remove_local_app(shared).unwrap();
        assert!(b.remove_local_app(shared).is_err());
        assert!(b.load(&index).unwrap().is_some());
        b.restore(snap.clone()).unwrap();
        assert_eq!(b.apps, snap.apps);
        for bad in [
            Place::New,
            Place::Document("../index.html".into()),
            Place::Document("image.png".into()),
        ] {
            let mut damaged = snap.clone();
            damaged.apps[0].launch = bad;
            assert!(b.restore(damaged).is_err());
            assert_eq!(b.apps, snap.apps);
        }
        let mut damaged = snap.clone();
        damaged.apps[1].id = damaged.apps[0].id;
        assert!(b.restore(damaged).is_err());
        let mut damaged = snap.clone();
        damaged.apps[0].shared_container = Some(99999);
        assert!(b.restore(damaged).is_err());
        assert_eq!(b.apps, snap.apps);
    }
    #[test]
    fn pinning_orders_visible_tabs_without_moving_contexts_or_changing_selection() {
        let mut b = b();
        let first = b.active().id;
        let second = b.new_tab(1).unwrap();
        let third = b.new_tab(0).unwrap();
        b.toggle_pin(second).unwrap();
        assert_eq!(b.active().id, third);
        assert_eq!(
            b.matches("").map(|t| t.id).collect::<Vec<_>>(),
            [second, first, third]
        );
        b.cycle(false).unwrap();
        assert_eq!(b.active().id, second);
        assert_eq!(b.active().container, 1);
        let another = b.new_workspace("Other").unwrap();
        assert!(b.toggle_pin(first).is_err());
        b.switch(0).unwrap();
        b.move_active(another).unwrap();
        assert!(b.active().pinned);
        assert_eq!(b.active().container, 1);
        let mut fresh = super::tests::b();
        fresh.restore(b.snapshot()).unwrap();
        assert!(fresh.active().pinned);
        assert_eq!(fresh.active().id, second);
        fresh.close(second).unwrap();
        assert_eq!(fresh.active().workspace, another);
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
    fn unicode_named_fragment_and_history_offsets_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let seed = dir.path().join("index.html");
        std::fs::write(&seed, "<title>Start</title>").unwrap();
        let path = dir.path().join("notes #1.HTML");
        std::fs::write(
            &path,
            "<title>Notes</title><p>First</p><p id='章'>Second</p>",
        )
        .unwrap();
        let mut b = Browser::new(&seed).unwrap();
        let view = b.go("notes%20%231.HTML#%E7%AB%A0", false).unwrap().unwrap();
        assert_eq!(
            view.local_location().unwrap().fragment.as_deref(),
            Some("章")
        );
        assert!(view.layout(400).anchor("章").is_some());
        assert_eq!(
            b.active().address(),
            "katakage://local/notes%20%231.HTML#章"
        );
        b.active_mut().set_scroll(47);
        b.go("#top", false).unwrap();
        b.active_mut().set_scroll(3);
        b.travel(-1).unwrap();
        assert_eq!(b.active().stored_scroll(), Some(47));
        b.travel(1).unwrap();
        assert_eq!(b.active().stored_scroll(), Some(3));
        b.bookmark();
        let session = b.snapshot();
        let mut reopened = Browser::new(&seed).unwrap();
        reopened.restore(session).unwrap();
        assert_eq!(
            reopened.active().address(),
            "katakage://local/notes%20%231.HTML#top"
        );
        assert!(reopened.marked());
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
    fn move_preserves_tab_id_container_history_and_scroll_on_restart() {
        let mut b = b();
        b.go("index.html", false).unwrap();
        let other = b.new_workspace("Desk").unwrap();
        b.switch(0).unwrap();
        b.new_container_copy("Music").unwrap();
        let ctx = b.active().container;
        b.go("study.html", true).unwrap();
        b.active_mut().set_scroll(33);
        let id = b.active().id;
        b.move_active(other).unwrap();
        assert_eq!(
            (
                b.workspace,
                b.active().id,
                b.active().container,
                b.active().scroll
            ),
            (other, id, ctx, 33)
        );
        let mut again = super::tests::b();
        again.restore(b.snapshot()).unwrap();
        assert_eq!(
            again.containers.iter().find(|c| c.id == ctx).unwrap().name,
            "Music"
        );
        assert_eq!(again.active().id, id);
        assert!(again.active().can_back());
        again.switch(0).unwrap();
        assert_ne!(again.active().id, id);
        assert!(again.select(id).is_err());
    }
    #[test]
    fn moving_only_tab_creates_clean_replacement_and_invalid_moves_do_not_mutate() {
        let mut b = b();
        let other = b.new_workspace("Desk").unwrap();
        let id = b.active().id;
        assert!(b.move_active(987).is_err());
        assert!(b.new_container_copy(" eDiToRiAl ").is_err());
        assert_eq!(b.active().id, id);
        b.move_active(0).unwrap();
        assert_eq!(b.active().id, id);
        b.switch(other).unwrap();
        assert_eq!(b.matches("").count(), 1);
        assert_ne!(b.active().id, id);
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

#[cfg(test)]
mod closed_tests {
    use super::*;
    #[test]
    fn reopen_is_workspace_scoped_and_keeps_real_identity_order_history() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("first.html");
        std::fs::write(&p, "<title>One</title>").unwrap();
        std::fs::write(d.path().join("second.html"), "<title>Two</title>").unwrap();
        let mut b = Browser::new(&p).unwrap();
        let id = b.active().id;
        b.go("first.html", false).unwrap();
        b.go("second.html", false).unwrap();
        b.active_mut().set_scroll(47);
        b.toggle_pin(id).unwrap();
        let w = b.workspace;
        b.close(id).unwrap();
        let standby = b.active().id;
        let other = b.new_workspace("Separate").unwrap();
        assert_eq!(b.workspace, other);
        assert!(!b.can_reopen());
        assert!(!b.reopen().unwrap());
        b.switch(w).unwrap();
        assert_eq!(b.active().id, standby);
        assert!(b.reopen().unwrap());
        assert_eq!(b.active().id, id);
        assert!(b.active().pinned);
        assert_eq!(b.active().stored_scroll(), Some(47));
        assert_eq!(b.active().title, "Two");
        assert!(!b.tabs.iter().any(|t| t.id == standby));
        assert!(b.active().can_back());
        b.travel(-1).unwrap();
        assert_eq!(b.active().title, "One");
        b.close(id).unwrap();
        let standby = b.active().id;
        b.go("second.html", false).unwrap();
        b.reopen().unwrap();
        assert!(
            b.tabs.iter().any(|t| t.id == standby && t.title == "Two"),
            "used replacement tab must survive"
        );
        let s = b.snapshot();
        let mut fresh = Browser::new(&p).unwrap();
        fresh.restore(s).unwrap();
        assert!(
            !fresh.can_reopen(),
            "closed list is deliberately memory-only"
        );
    }
}

#[derive(Clone, Debug)]
pub struct Completion {
    pub title: String,
    pub place: Place,
}
impl Browser {
    /// Local, bounded and side-effect free. Never enumerate directories or ask a service.
    pub fn completions(&self, input: &str, builtin: bool) -> Vec<Completion> {
        let q = input.trim().to_lowercase();
        if q.is_empty() || q.chars().count() > 256 || q.chars().any(char::is_control) {
            return vec![];
        }
        let active = self.active();
        let mut choices: Vec<(usize, usize, usize, Completion)> = vec![];
        let mut seq = 0usize;
        let mut consider = |title: &str, place: &Place, source: usize| {
            let Some(path) = place.path() else { return };
            let short = path.to_string_lossy().replace('\\', "/");
            let name = short.rsplit('/').next().unwrap_or(&short);
            let low = title.to_lowercase();
            let path_low = short.to_lowercase();
            let base = name.to_lowercase();
            let rank = if low == q || path_low == q || base == q {
                0
            } else if low.starts_with(&q) || base.starts_with(&q) {
                1
            } else if low.split_whitespace().any(|w| w.starts_with(&q)) || path_low.starts_with(&q)
            {
                2
            } else if low.contains(&q) || path_low.contains(&q) {
                3
            } else {
                return;
            };
            let display = if title.is_empty() { name } else { title };
            choices.push((
                rank,
                source,
                seq,
                Completion {
                    title: display.to_owned(),
                    place: place.clone(),
                },
            ));
            seq += 1;
        };
        let mut ctx: Vec<_> = self
            .tabs
            .iter()
            .rev()
            .filter(|t| t.workspace == self.workspace && t.container == active.container)
            .take(48)
            .collect();
        if let Some(i) = ctx.iter().position(|t| t.id == active.id) {
            ctx.swap(0, i)
        } else {
            ctx.insert(0, active)
        }
        for t in &ctx {
            consider(&t.title, t.place(), 0);
        }
        for t in &ctx {
            for p in t.trail[..=t.cursor].iter().rev().take(12) {
                consider("", p, 3);
            }
        }
        // Bookmarks are global when explicitly opened in the Bookmarks menu. Do not suggest
        // another workspace/container's custom title merely because a bookmark exists there.
        for (title, p) in self.bookmarks.iter().take(96) {
            if ctx.iter().any(|t| t.trail.contains(p)) {
                consider(title, p, 1)
            }
        }
        if builtin {
            for (path, title) in [
                ("index.html", "Lightwell"),
                ("study.html", "Study"),
                ("workbench/index.html", "Work Bench"),
                ("workbench/cards.html", "Specimen Cards"),
                ("workbench/typography.html", "Letterforms"),
                ("workbench/gallery.html", "Sketch Index"),
                ("workbench/picture.html", "The engawa"),
                ("workbench/records.html", "Materials Ledger"),
                ("workbench/disclosure.html", "Folded plan"),
                ("workbench/choices.html", "Local choices"),
            ] {
                consider(title, &Place::Document(path.into()), 2)
            }
        }
        choices.sort_by_key(|(r, s, i, _)| (*r, *s, *i));
        let mut out: Vec<Completion> = Vec::with_capacity(6);
        for (_, _, _, c) in choices {
            if !out.iter().any(|old| old.place == c.place) {
                out.push(c);
                if out.len() == 6 {
                    break;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod completion_tests {
    use super::*;
    #[test]
    fn no_scan_no_remote_and_no_cross_workspace_or_container_suggestions() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("one.html");
        std::fs::write(&p, "<title>Visible atlas</title>").unwrap();
        std::fs::write(
            d.path().join("draft.html"),
            "<title>Unopened secret draft</title>",
        )
        .unwrap();
        std::fs::write(
            d.path().join("private.html"),
            "<title>Warehouse payroll</title>",
        )
        .unwrap();
        let mut b = Browser::new(&p).unwrap();
        b.go("one.html", false).unwrap();
        assert!(b.completions("draft", false).is_empty());
        assert!(b.completions("Sketch Index", false).is_empty());
        assert_eq!(b.completions("atlas", false)[0].title, "Visible atlas");
        b.new_container_copy("Office").unwrap();
        b.go("private.html", false).unwrap();
        b.bookmark();
        assert_eq!(b.completions("payroll", false).len(), 1);
        let office = b.active().id;
        b.cycle(false).unwrap();
        assert_ne!(b.active().id, office);
        assert!(b.completions("payroll", false).is_empty());
        assert!(b.completions("private", false).is_empty());
        let w = b.workspace;
        b.new_workspace("Separate").unwrap();
        assert!(b.completions("atlas", false).is_empty());
        b.switch(w).unwrap();
        assert!(b.completions("https://remote.invalid", true).is_empty());
        assert_eq!(b.completions("letter", true)[0].title, "Letterforms");
        assert!(b.completions("", true).is_empty());
    }
}

impl Browser {
    pub fn open_chosen(&mut self, path: &Path) -> Result<Option<View>, String> {
        if !katakage::resource::is_html(path) {
            return Err("Choose an .html or .htm document.".into());
        }
        let relative = chosen_relative(&self.root, path)
            .or_else(|| {
                self.chooser_spellings.iter().find_map(|spelling| {
                    let relative = chosen_relative(spelling, path)?;
                    // Check only the already trusted startup directory, never an arbitrary chosen path.
                    (spelling.canonicalize().ok().as_deref() == Some(self.root.as_path()))
                        .then_some(relative)
                })
            })
            .ok_or("Choose a document inside this workspace’s local folder.")?;
        let canonical = self
            .root
            .join(&relative)
            .canonicalize()
            .map_err(|_| "The selected document is no longer available.")?;
        let scoped = canonical
            .strip_prefix(&self.root)
            .map_err(|_| "The selected document is outside this workspace’s local folder.")?;
        if !canonical.is_file() || !katakage::resource::is_html(scoped) {
            return Err("Choose a regular HTML document inside this workspace.".into());
        }
        self.open_place(Place::Document(scoped.to_owned()))
    }
}
/// The OS dialog can use the spelling originally chosen by the user, whereas the
/// engine stores its canonical root. Keep only directories that match that root;
/// these aliases are process-local and never add another filesystem scope.
fn trusted_chooser_spellings(entry: &Path, root: &Path) -> Vec<PathBuf> {
    let mut spellings = Vec::new();
    if let Ok(absolute) = std::path::absolute(entry) {
        if let Some(parent) = absolute.parent() {
            spellings.push(parent.to_owned());
        }
    }
    #[cfg(target_os = "macos")]
    for (private, ordinary) in [("/private/var", "/var"), ("/private/tmp", "/tmp")] {
        if let Ok(tail) = root.strip_prefix(private) {
            spellings.push(Path::new(ordinary).join(tail));
        }
    }
    spellings.retain(|p| {
        p != root
            && !p
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            && p.canonicalize().ok().as_deref() == Some(root)
    });
    spellings.sort();
    spellings.dedup();
    spellings
}
/// Rejects unrelated, relative and device/UNC paths lexically before touching the selected file.
/// Windows' chooser may return ordinary drive paths whereas canonical roots have a verbatim prefix.
fn chosen_relative(root: &Path, file: &Path) -> Option<PathBuf> {
    use std::path::Component;
    if !file.is_absolute() || file.components().any(|c| matches!(c, Component::ParentDir)) {
        return None;
    }
    #[cfg(not(windows))]
    {
        let relative = file.strip_prefix(root).ok()?;
        (!relative.as_os_str().is_empty()).then(|| relative.to_owned())
    }
    #[cfg(windows)]
    {
        use std::{ffi::OsStr, path::Prefix};
        fn parts(p: &Path) -> Option<(u8, Vec<&OsStr>)> {
            let mut c = p.components();
            let drive = match c.next()? {
                Component::Prefix(prefix) => match prefix.kind() {
                    Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d.to_ascii_uppercase(),
                    _ => return None,
                },
                _ => return None,
            };
            let mut out = vec![];
            for part in c {
                match part {
                    Component::Normal(n) => out.push(n),
                    Component::RootDir | Component::CurDir => {}
                    _ => return None,
                }
            }
            Some((drive, out))
        }
        let (r, root_parts) = parts(root)?;
        let (f, file_parts) = parts(file)?;
        if r != f || file_parts.len() <= root_parts.len() {
            return None;
        }
        if !root_parts.iter().zip(&file_parts).all(|(a, b)| {
            a == b
                || a.to_str()
                    .zip(b.to_str())
                    .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
        }) {
            return None;
        }
        Some(file_parts[root_parts.len()..].iter().collect())
    }
}

#[cfg(test)]
mod chooser_paths {
    use super::*;
    #[cfg(unix)]
    #[test]
    fn chooser_accepts_the_verified_startup_directory_spelling() {
        use std::{fs, os::unix::fs::symlink};
        let d = tempfile::tempdir().unwrap();
        let data = d.path().join("real-notes");
        let alias = d.path().join("chosen-notes");
        fs::create_dir(&data).unwrap();
        symlink(&data, &alias).unwrap();
        fs::write(data.join("one.html"), "<title>One</title>").unwrap();
        fs::write(data.join("two.html"), "<title>Two</title>").unwrap();
        let mut b = Browser::new(&alias.join("one.html")).unwrap();
        b.open_chosen(&alias.join("two.html")).unwrap();
        assert_eq!(b.active().title, "Two");
        assert_eq!(b.active().place().path(), Some(Path::new("two.html")));
        assert!(b
            .open_chosen(&d.path().join("not-part-of-root.html"))
            .is_err());
    }
    #[test]
    fn chooser_keeps_scope_and_cancellation_does_not_create_history() {
        let d = tempfile::tempdir().unwrap();
        let e = tempfile::tempdir().unwrap();
        let seed = d.path().join("notes.html");
        std::fs::write(&seed, "<title>Notebook</title>").unwrap();
        let mut b = Browser::new(&seed).unwrap();
        b.go("notes.html", false).unwrap();
        let id = b.active().id;
        assert!(b.open_chosen(&e.path().join("other.html")).is_err());
        assert!(b.open_chosen(&d.path().join("image.png")).is_err());
        assert!(b.open_chosen(Path::new("notes.html")).is_err());
        assert!(b.open_chosen(&d.path().join("not-there.htm")).is_err());
        std::fs::create_dir(d.path().join("folder.html")).unwrap();
        assert!(b.open_chosen(&d.path().join("folder.html")).is_err());
        assert_eq!(b.active().id, id);
        assert_eq!(b.active().title, "Notebook");
        let p = d.path().join("Leaf #2.HTM");
        std::fs::write(&p, "<title>Leaf</title>").unwrap();
        b.open_chosen(&p).unwrap();
        assert_eq!(b.active().title, "Leaf");
        let address = b.active().address();
        assert!(address.contains("%23"));
        b.go(&address, false).unwrap();
        assert_eq!(b.active().title, "Leaf");
        b.travel(-1).unwrap();
        assert_eq!(b.active().title, "Notebook");
    }
}

#[cfg(test)]
mod selected_folders {
    use super::*;
    #[test]
    fn chosen_empty_root_needs_no_index_and_folder_name_is_not_a_url_permission() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("quiet");
        std::fs::create_dir(&dir).unwrap();
        let mut local = Browser::from_selected_folder(&dir).unwrap();
        assert_eq!(local.active().place(), &Place::New);
        assert!(local.bookmarks.is_empty());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let page = dir.join("page.html");
        std::fs::write(&page, "<title>In this folder</title>").unwrap();
        assert!(Browser::from_selected_folder(&page).is_err());
        assert!(Browser::from_selected_folder(Path::new("relative")).is_err());
        assert!(Browser::from_selected_folder(&dir.join("../quiet")).is_err());
        assert!(Browser::from_selected_folder(dir.ancestors().last().unwrap()).is_err());
        assert!(local.open_chosen(&page).is_ok());
        assert_eq!(local.active().title, "In this folder");
    }
}
