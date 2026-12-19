//! The bounded local document session. This is not a web origin, sandbox or account container.
use crate::{
    assets_cache::Assets,
    controls::{self, ChoiceKey},
    dom::Document,
    layout::{layout_cached, DisclosureKey, Scene},
    resource::{self, Location},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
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
    pub path: PathBuf,
    pub title: String,
    icon: Option<PageIcon>,
    application_name: Option<String>,
    instance: u64,
    disclosures: HashMap<usize, bool>,
    choices: controls::Book,
    source_fingerprint: (usize, u64),
    document: Document,
    assets: Assets,
}
impl Page {
    /// A short, visible label for this local page, if the HTML author supplied one.
    /// It is not a launch URL, identity, permission or manifest.
    pub fn application_name(&self) -> Option<&str> {
        self.application_name.as_deref()
    }
    /// Explicit, bounded local <link rel="icon"> only. No fallback I/O or URLs.
    pub fn icon(&self) -> Option<&PageIcon> {
        self.icon.as_ref()
    }
    fn read(root: &Path, path: &Path) -> Result<Self, String> {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        if !path.starts_with(root) || !resource::is_html(&path) || !path.is_file() {
            return Err("Expected HTML in the fixture directory".into());
        }
        let source = resource::text(&path, 2_000_000)?;
        let source_fingerprint = (
            source.len(),
            std::hash::BuildHasher::hash_one(
                &std::hash::BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::new(),
                source.as_bytes(),
            ),
        );
        let doc = Document::parse(&source)?;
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
        let application_name = app_name::from_head(&doc);
        let assets = Assets::new(root, &path);
        let choices = controls::Book::new(&doc);
        Ok(Self {
            path,
            title,
            icon,
            application_name,
            instance: crate::text_selection::epoch(),
            disclosures: HashMap::new(),
            choices,
            source_fingerprint,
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
        self.layout_size(width, None, 1.)
    }
    pub fn layout_viewport(&self, width: i32, height: i32) -> Scene {
        self.layout_size(width, Some(height), 1.)
    }
    /// Choose local image candidates at this density; CSS viewport coordinates stay logical.
    pub fn layout_viewport_at_scale(&self, width: i32, height: i32, density: f32) -> Scene {
        self.layout_size(width, Some(height), density)
    }
    fn layout_size(&self, width: i32, height: Option<i32>, density: f32) -> Scene {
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
        (!self.page.disclosures.is_empty()).then(|| DisclosureState {
            root: self.root.clone(),
            path: self.page.path.clone(),
            source_fingerprint: self.page.source_fingerprint,
            overrides: self.page.disclosures.clone(),
        })
    }
    /// Reapply state only to a freshly verified copy of the exact same local
    /// document. This visual hint is not an authenticity or permissions check.
    pub fn restore_disclosures(&mut self, snapshot: &DisclosureState) -> bool {
        if snapshot.root != self.root
            || snapshot.path != self.page.path
            || snapshot.source_fingerprint != self.page.source_fingerprint
        {
            return false;
        }
        self.page.disclosures.clone_from(&snapshot.overrides);
        true
    }
    pub fn snapshot_choices(&self) -> Option<ChoiceState> {
        let changes = self.page.choices.changes();
        if changes.is_empty() {
            return None;
        }
        Some(ChoiceState {
            root: self.root.clone(),
            path: self.page.path.clone(),
            source_fingerprint: self.page.source_fingerprint,
            changes,
        })
    }
    pub fn restore_choices(&mut self, state: &ChoiceState) -> bool {
        state.root == self.root
            && state.path == self.page.path
            && state.source_fingerprint == self.page.source_fingerprint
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
