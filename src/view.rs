//! Parsed static pages. Only local views carry a filesystem capability.
use crate::{
    assets_cache::Assets,
    controls::{self, ChoiceKey},
    dom::Document,
    layout::{layout_cached, layout_cancelable, DisclosureKey, LayoutFailure, Scene},
    resource::{self, Location},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, Arc},
};

mod app_name;
mod page_icon;
pub use page_icon::PageIcon;

/// Ephemeral disclosure state. Does not contain HTML text, execute any action
/// or grant access to the named file. Not a serializable browser profile.
#[derive(Clone)]
pub struct DisclosureState {
    root: PathBuf,
    path: PathBuf,
    source_fingerprint: (usize, u64),
    overrides: HashMap<usize, bool>,
}
/// Checkbox/radio presentation choices for returning to one unchanged local
/// document in the same tab. No text inputs and never a disk profile.
#[derive(Clone)]
pub struct ChoiceState {
    root: PathBuf,
    path: PathBuf,
    source_fingerprint: (usize, u64),
    changes: Vec<(usize, bool)>,
}
pub struct Page {
    pub title: String,
    icon: Option<PageIcon>,
    application_name: Option<String>,
    instance: u64,
    disclosures: HashMap<usize, bool>,
    choices: controls::Book,
    source_fingerprint: Option<(usize, u64)>,
    document: Arc<Document>,
    assets: Assets,
}
impl Page {
    /// Local metadata has no launch or install authority. Web pages do not
    /// receive an app label or a local icon from fixture paths.
    pub fn application_name(&self) -> Option<&str> {
        self.application_name.as_deref()
    }
    pub fn icon(&self) -> Option<&PageIcon> {
        self.icon.as_ref()
    }
    fn with_document(
        document: Arc<Document>,
        source_fingerprint: Option<(usize, u64)>,
        fallback: &str,
        assets: Assets,
        icon: Option<PageIcon>,
        application_name: Option<String>,
    ) -> Self {
        let title = document
            .nodes
            .iter()
            .position(|n| n.tag() == "title")
            .map(|i| {
                document
                    .text(i)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback.into());
        let choices = controls::Book::new(&document);
        Self {
            title,
            icon,
            application_name,
            instance: crate::text_selection::epoch(),
            disclosures: HashMap::new(),
            choices,
            source_fingerprint,
            document,
            assets,
        }
    }
    fn read(root: &Path, path: &Path) -> Result<(Self, PathBuf), String> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        if !path.starts_with(root) || !resource::is_html(&path) || !path.is_file() {
            return Err("Expected HTML in the fixture directory".into());
        }
        let source = resource::text(&path, 2_000_000)?;
        let doc = Document::parse(&source)?;
        let icon = page_icon::load(root, &path, &doc);
        let application_name = app_name::from_head(&doc);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let fingerprint = (
            source.len(),
            std::hash::BuildHasher::hash_one(
                &std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::new(),
                source.as_bytes(),
            ),
        );
        let page = Self::with_document(
            Arc::new(doc),
            Some(fingerprint),
            &name,
            Assets::new(root, &path),
            icon,
            application_name,
        );
        Ok((page, path))
    }
}

struct LocalHistory {
    root: PathBuf,
    current: Location,
    back: Vec<Location>,
    forward: Vec<Location>,
}
enum ViewSource {
    Local(LocalHistory),
    Web,
    Projected(Arc<crate::remote_projection::RemoteProjection>),
}
pub struct View {
    pub page: Page,
    source: ViewSource,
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
        let (page, path) = Page::read(&root, &at)?;
        let current = Location {
            path,
            fragment: None,
        };
        Ok(Self {
            page,
            source: ViewSource::Local(LocalHistory {
                root,
                current,
                back: vec![],
                forward: vec![],
            }),
        })
    }
    /// Creates an isolated web view from bounded in-memory inputs. None of its
    /// APIs use a local path, even if an author names a real local document.
    pub fn web(
        markup: &crate::web_document::WebMarkup,
        fallback_title: &str,
        resources: Arc<crate::web_document::StaticResources>,
    ) -> Self {
        let page = Page::with_document(
            markup.document.clone(),
            None,
            fallback_title,
            Assets::web(resources),
            None,
            None,
        );
        Self {
            page,
            source: ViewSource::Web,
        }
    }
    /// Display an already validated remote raster and inert metadata rather
    /// than parsing a remote stylesheet, document, or compressed image.
    pub fn remote_projection(p: Arc<crate::remote_projection::RemoteProjection>) -> Self {
        let placeholder = Document::parse("").expect("empty, browser-owned document must parse");
        let page = Page::with_document(
            Arc::new(placeholder),
            None,
            &p.title,
            Assets::web(Arc::new(crate::web_document::StaticResources::default())),
            None,
            None,
        );
        Self {
            page,
            source: ViewSource::Projected(p),
        }
    }
    pub fn projected(&self) -> Option<&crate::remote_projection::RemoteProjection> {
        match &self.source {
            ViewSource::Projected(p) => Some(p),
            _ => None,
        }
    }
    pub fn projected_text(&self) -> Option<&str> {
        self.projected().map(|p| p.text.as_str())
    }
    pub fn local_root(&self) -> Option<&Path> {
        match &self.source {
            ViewSource::Local(s) => Some(&s.root),
            ViewSource::Web | ViewSource::Projected(_) => None,
        }
    }
    pub fn local_location(&self) -> Option<&Location> {
        match &self.source {
            ViewSource::Local(s) => Some(&s.current),
            ViewSource::Web | ViewSource::Projected(_) => None,
        }
    }
    pub fn local_path(&self) -> Option<&Path> {
        self.local_location().map(|l| l.path.as_path())
    }
    pub fn layout(&self, width: i32) -> Scene {
        self.layout_size(width, None, 1.)
    }
    pub fn layout_viewport(&self, width: i32, height: i32) -> Scene {
        self.layout_size(width, Some(height), 1.)
    }
    /// Choose local image candidates at this density; CSS viewport coordinates stay logical.
    pub fn layout_viewport_at_scale(&self, width: i32, height: i32, density: f32) -> Scene {
        self.layout_size(width, Some(height), density)
    }
    /// Prepare a static viewport while another thread may cancel remounting.
    /// No partial scene is returned. Syntax and document authority do not change.
    pub fn layout_while_current(
        &self,
        width: i32,
        height: i32,
        density: f32,
        canceled: &AtomicBool,
    ) -> Result<Scene, LayoutFailure> {
        if let Some(p) = self.projected() {
            if canceled.load(std::sync::atomic::Ordering::Acquire) {
                return Err(LayoutFailure::Superseded);
            }
            return Ok(Scene::from_remote_projection(
                width,
                Some(height),
                density,
                p,
            ));
        }
        layout_cancelable(
            &self.page.document,
            width,
            Some(height),
            density,
            &self.page.assets,
            self.page.instance,
            &self.page.disclosures,
            &self.page.choices,
            Some(canceled),
        )
    }
    fn layout_size(&self, width: i32, height: Option<i32>, density: f32) -> Scene {
        if let Some(p) = self.projected() {
            return Scene::from_remote_projection(width, height, density, p);
        }
        layout_cached(
            &self.page.document,
            width,
            height,
            density,
            &self.page.assets,
            self.page.instance,
            &self.page.disclosures,
            &self.page.choices,
        )
    }
    /// Store only modified disclosure choices. Bind this to the current tab in the shell.
    pub fn snapshot_disclosures(&self) -> Option<DisclosureState> {
        let local = self.local_location()?;
        let root = self.local_root()?.to_owned();
        let fingerprint = self.page.source_fingerprint?;
        (!self.page.disclosures.is_empty()).then(|| DisclosureState {
            root,
            path: local.path.clone(),
            source_fingerprint: fingerprint,
            overrides: self.page.disclosures.clone(),
        })
    }
    /// Reapply state only to a freshly verified copy of the exact same local
    /// document. This visual hint is not an authenticity or permissions check.
    pub fn restore_disclosures(&mut self, snapshot: &DisclosureState) -> bool {
        if self.local_root() != Some(snapshot.root.as_path())
            || self.local_path() != Some(snapshot.path.as_path())
            || Some(snapshot.source_fingerprint) != self.page.source_fingerprint
        {
            return false;
        }
        self.page.disclosures.clone_from(&snapshot.overrides);
        true
    }
    pub fn snapshot_choices(&self) -> Option<ChoiceState> {
        let local = self.local_location()?;
        let root = self.local_root()?.to_owned();
        let changes = self.page.choices.changes();
        if changes.is_empty() {
            return None;
        }
        Some(ChoiceState {
            root,
            path: local.path.clone(),
            source_fingerprint: self.page.source_fingerprint?,
            changes,
        })
    }
    pub fn restore_choices(&mut self, state: &ChoiceState) -> bool {
        self.local_root() == Some(state.root.as_path())
            && self.local_path() == Some(state.path.as_path())
            && Some(state.source_fingerprint) == self.page.source_fingerprint
            && self.page.choices.restore(&state.changes)
    }
    /// The browser's sequential Tab order, distinct from the full list of
    /// accessible actions. Arrow keys and assistive actions may still focus
    /// other options in a visible named group.
    pub fn next_tab_stop(
        &self,
        scene: &Scene,
        from: Option<usize>,
        backward: bool,
    ) -> Option<usize> {
        let book = &self.page.choices;
        let stops = book.radio_stops(scene.choices(), self.page.instance, backward);
        let all = scene.keyboard_items();
        let eligible = |item: &&crate::layout::KeyboardItem<'_>| {
            if from.is_some_and(|id| {
                if backward {
                    item.id >= id
                } else {
                    item.id <= id
                }
            }) {
                return false;
            }
            match item.interaction {
                crate::layout::Interaction::Choice(k) => {
                    k.page == self.page.instance
                        && !from.is_some_and(|id| book.same_named_radio_group(id, k.node))
                        && (!book.same_named_radio_group(k.node, k.node) || stops.contains(&k.node))
                }
                _ => true,
            }
        };
        if backward {
            all.iter().rev().find(eligible)
        } else {
            all.iter().find(eligible)
        }
        .map(|v| v.id)
    }
    /// Next keyboard choice in the same form + named radio group. Only controls
    /// actually laid out by this same document are eligible (not display:none
    /// or inside a closed disclosure). The returned key grants no file access.
    pub fn adjacent_radio(
        &self,
        scene: &Scene,
        current: ChoiceKey,
        backward: bool,
    ) -> Option<ChoiceKey> {
        if current.page != self.page.instance
            || !self
                .page
                .choices
                .same_named_radio_group(current.node, current.node)
        {
            return None;
        }
        let mut group: Vec<_> = scene
            .choices()
            .iter()
            .filter(|v| {
                v.key.page == current.page
                    && !v.disabled
                    && self
                        .page
                        .choices
                        .same_named_radio_group(current.node, v.key.node)
            })
            .map(|v| v.key)
            .collect();
        group.sort_by_key(|v| v.node);
        let i = group.iter().position(|v| *v == current)?;
        let n = if backward {
            if i == 0 {
                group.len() - 1
            } else {
                i - 1
            }
        } else {
            (i + 1) % group.len()
        };
        Some(group[n])
    }
    /// Edit a single, in-memory checkbox/radio choice. No form is submitted.
    pub fn toggle_choice(&mut self, key: ChoiceKey) -> Result<bool, String> {
        if key.page != self.page.instance {
            return Err("Control belongs to another page instance".into());
        }
        self.page.choices.toggle(key.node)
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
        let default = node.attr("open").is_some();
        let on = !self
            .page
            .disclosures
            .get(&key.node)
            .copied()
            .unwrap_or(default);
        if on == default {
            self.page.disclosures.remove(&key.node);
        } else {
            self.page.disclosures.insert(key.node, on);
        }
        Ok(on)
    }
    fn local_history(&mut self) -> Result<&mut LocalHistory, String> {
        match &mut self.source {
            ViewSource::Local(s) => Ok(s),
            ViewSource::Web | ViewSource::Projected(_) => {
                Err("A web view has no local navigation authority.".into())
            }
        }
    }
    fn visit(&mut self, mut next: Location) -> Result<Location, String> {
        let local = self.local_history()?;
        // A fragment change does not reread or reparse the current document.
        if local.current.path != next.path {
            let (page, path) = Page::read(&local.root, &next.path)?;
            next.path = path;
            self.page = page;
        }
        Ok(std::mem::replace(&mut self.local_history()?.current, next))
    }
    pub fn follow(&mut self, href: &str) -> Result<(), String> {
        let local = self.local_history()?;
        let next = resource::location(&local.root, &local.current.path, href)?;
        if next != local.current {
            let previous = self.visit(next)?;
            let local = self.local_history()?;
            local.back.push(previous);
            local.forward.clear();
        }
        Ok(())
    }
    pub fn back(&mut self) -> Result<bool, String> {
        let Some(p) = self.local_history()?.back.last().cloned() else {
            return Ok(false);
        };
        let prev = self.visit(p)?;
        let local = self.local_history()?;
        local.back.pop();
        local.forward.push(prev);
        Ok(true)
    }
    pub fn forward(&mut self) -> Result<bool, String> {
        let Some(p) = self.local_history()?.forward.last().cloned() else {
            return Ok(false);
        };
        let prev = self.visit(p)?;
        let local = self.local_history()?;
        local.forward.pop();
        local.back.push(prev);
        Ok(true)
    }
    pub fn reload(&mut self) -> Result<(), String> {
        let local = self.local_history()?;
        let (page, path) = Page::read(&local.root, &local.current.path)?;
        local.current.path = path;
        self.page = page;
        Ok(())
    }
}

#[cfg(test)]
mod web_view_tests {
    use super::*;
    use crate::web_document::{StaticResources, WebMarkup};

    #[test]
    fn history_reuses_immutable_web_markup_without_reusing_view_controls() {
        let parsed = WebMarkup::parse("<title>Article</title><details><summary>Open me</summary><p>Document note</p></details>").unwrap();
        let data = Arc::new(StaticResources::default());
        let mut first = View::web(&parsed, "Page", data.clone());
        let mut second = View::web(&parsed, "Page", data);
        assert!(Arc::ptr_eq(&first.page.document, &second.page.document));
        let key = first.layout(380).disclosures()[0].key;
        let other = second.layout(380).disclosures()[0].key;
        assert_ne!(key, other);
        assert!(first.toggle_disclosure(key).unwrap());
        assert!(second.toggle_disclosure(key).is_err());
        assert!(first.layout(380).disclosures()[0].open);
        assert!(!second.layout(380).disclosures()[0].open);
    }
}
