//! The native renderer hosts a first-party fixture engine. It does not embed a web view.
mod clockface;
mod docbadge;
mod docsem;
mod findbar;
mod frame;
#[cfg(all(feature = "https-lab", target_os = "linux"))]
mod lab_broker_http;
#[cfg(feature = "https-lab")]
mod lab_dns;
#[cfg(feature = "https-lab")]
mod lab_error;
#[cfg(feature = "https-lab")]
mod lab_ipc;
#[cfg(all(feature = "https-lab", target_os = "linux"))]
mod lab_linux_sandbox;
#[cfg(feature = "https-lab")]
mod lab_preparation;
#[cfg(feature = "https-lab")]
mod lab_process;
#[cfg(all(feature = "https-lab", target_os = "linux"))]
mod lab_render_process;
#[cfg(all(feature = "https-lab", target_os = "linux"))]
mod lab_render_wire;
#[cfg(feature = "https-lab")]
mod lab_session;
#[cfg(all(feature = "https-lab", target_os = "linux"))]
mod lab_socketbroker;
#[cfg(feature = "https-lab")]
mod lab_transport;
mod model;
#[cfg(feature = "qa-local-apps")]
mod native_apps_probe;
mod native_choice_probe;
mod native_folder_probe;
#[cfg(target_os = "windows")]
mod native_game_probe;
mod native_probe;
mod newtab;
mod offline_game;
mod omnibox;
mod pagefocus;
mod picker;
mod profile;
mod reading_zoom;
mod selection;
mod smoke;
mod standalone;
mod tictactoe_view;
mod wallpaper;
mod window_chrome;
use katakage::{layout::Scene, paint::Surface, view::View};
use model::{Browser, Place, SavedSession};
use profile::{Mode, Profile, ProfileFile, Settings};
use slint::{ComponentHandle, ModelRc, Rgb8Pixel, SharedPixelBuffer, Timer};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

// Separate native windows have passed the Windows provider check. Keep other
// desktop builds opt-in until their own native window checks can run.
const LOCAL_APPS_AVAILABLE: bool = cfg!(any(target_os = "windows", feature = "qa-local-apps"));

slint::slint! { export { ShellWindow, ShellFaces, DocumentSemantic, TabItem, MenuItemData, Favorite, FaceTile, CompletionRow, GameSquare } from "ui/shell.slint"; }
fn rows<T: 'static + Clone>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(slint::VecModel::from(items)))
}
fn menu(action: &str, title: &str, chosen: bool) -> MenuItemData {
    MenuItemData {
        action: action.into(),
        title: title.into(),
        chosen,
    }
}
#[derive(Clone)]
enum ActionTarget {
    Link(String),
    Disclosure(katakage::layout::DisclosureKey),
    Choice(katakage::controls::ChoiceKey),
}
impl From<katakage::layout::Interaction<'_>> for ActionTarget {
    fn from(a: katakage::layout::Interaction<'_>) -> Self {
        match a {
            katakage::layout::Interaction::Link(s) => Self::Link(s.to_owned()),
            katakage::layout::Interaction::Disclosure(k) => Self::Disclosure(k),
            katakage::layout::Interaction::Choice(k) => Self::Choice(k),
        }
    }
}
struct App {
    ui: slint::Weak<ShellWindow>,
    browser: Browser,
    view: Option<View>,
    standalone_name: Option<String>,
    app_dedicated: bool,
    #[cfg(feature = "https-lab")]
    lab: lab_session::Lab,
    games: std::collections::BTreeMap<model::Id, katakage::tictactoe::Game>,
    offline_games: std::collections::BTreeSet<model::Id>,
    opened_apps: Vec<(model::Id, ShellWindow)>,
    view_owner: model::Id,
    pending_document: Option<picker::Ticket>,
    picker_serial: u64,
    explicit_folder: bool,
    complete: omnibox::Complete,
    builtin_catalog: bool,
    auxiliary: Option<(i32, i32, String)>,
    // These are tiny UI overrides, never page content, and never serialized to the profile.
    document_states: std::collections::VecDeque<(
        model::Id,
        PathBuf,
        (
            Option<katakage::view::DisclosureState>,
            Option<katakage::view::ChoiceState>,
        ),
    )>,
    scene: Option<Scene>,
    size: (i32, i32),
    paint_scale: f32,
    zoom: reading_zoom::ReadingZoom,
    wheel_fraction: f32,
    clean_frame: Option<Surface>,
    last_row_update: Option<katakage::paint::ScrollPaint>,
    semantic_generation: i32,
    semantic_viewport: Option<(i32, i32, i32, i32)>,
    corners_scale: f32,
    selection: selection::Selection,
    page_focus: pagefocus::PageFocus,
    icons: std::collections::VecDeque<(PathBuf, slint::Image)>,
    tab_context: Option<model::Id>,
    find: findbar::FindBar,
    panel: String,
    query: String,
    compact: bool,
    classic: bool,
    notice: String,
    seed: PathBuf,
    settings: Settings,
    profile: Option<Profile>,
    other_sessions: Vec<SavedSession>,
    art: newtab::ArtState,
    request: u64,
}
impl App {
    fn new(ui: &ShellWindow, seed: &Path, open_initial: bool) -> Result<Self, String> {
        // Preserve the user's actual root spelling for the native chooser. Internal file
        // access and persisted scope still use the independently canonicalized path.
        let mut browser = Browser::new(seed)?;
        let seed = seed
            .canonicalize()
            .map_err(|e| format!("Cannot open local fixture: {e}"))?;
        let mut view = None;
        if open_initial {
            view = browser.open_place(Place::Document(seed.file_name().unwrap().into()))?;
        }
        Self::from_browser(ui, seed, browser, view)
    }
    fn from_browser(
        ui: &ShellWindow,
        seed: PathBuf,
        browser: Browser,
        view: Option<View>,
    ) -> Result<Self, String> {
        let mut me = Self {
            standalone_name: None,
            app_dedicated: true,
            #[cfg(feature = "https-lab")]
            lab: Default::default(),
            games: Default::default(),
            offline_games: Default::default(),
            opened_apps: vec![],
            ui: ui.as_weak(),
            view_owner: browser.active().id,
            pending_document: None,
            picker_serial: 0,
            explicit_folder: false,
            complete: Default::default(),
            builtin_catalog: false,
            document_states: Default::default(),
            auxiliary: None,
            browser,
            view,
            scene: None,
            size: (0, 0),
            semantic_generation: 0,
            semantic_viewport: None,
            paint_scale: 0.,
            zoom: Default::default(),
            wheel_fraction: 0.,
            clean_frame: None,
            last_row_update: None,
            corners_scale: 0.,
            selection: Default::default(),
            page_focus: Default::default(),
            icons: Default::default(),
            tab_context: None,
            find: Default::default(),
            panel: String::new(),
            query: String::new(),
            compact: true,
            classic: false,
            notice: String::new(),
            seed,
            settings: Settings::default(),
            profile: None,
            other_sessions: Vec::new(),
            art: newtab::ArtState::new(),
            request: 0,
        };
        me.cache_current_icon();
        Ok(me)
    }
    fn bind_profile(&mut self, p: Profile, explicit: bool) {
        match p.read() {
            Ok(Some(data)) => {
                self.settings = data.settings;
                self.classic = self.settings.mode == Mode::Classic;
                self.compact = self.settings.compact;
                let mut own = None;
                for session in data.sessions {
                    if Some(session.scope()) == self.seed.parent() {
                        own = Some(session)
                    } else {
                        self.other_sessions.push(session)
                    }
                }
                if let Some(session) = own {
                    if let Err(e) = self.browser.restore(session) {
                        self.notice = format!("{e} Your saved session has not been overwritten.");
                        return;
                    }
                    if explicit {
                        let name: PathBuf = self.seed.file_name().unwrap().into();
                        let existing = self
                            .browser
                            .tabs
                            .iter()
                            .find(|t| {
                                t.workspace == self.browser.workspace
                                    && t.place() == &Place::Document(name.clone())
                            })
                            .map(|t| t.id);
                        if let Some(id) = existing {
                            let _ = self.browser.select(id);
                        } else if self.browser.new_tab(0).is_ok() {
                            let _ = self.browser.open_place(Place::Document(name));
                        }
                    }
                    match self.browser.mount() {
                        Ok(v) => self.view = v,
                        Err(_) => {
                            self.view = None;
                            self.notice="Could not reopen the saved local page. Its history and bookmark remain in the profile.".into();
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(e) => {
                self.notice = format!("{e} This window will not overwrite it.");
                return;
            }
        }
        self.view_owner = self.browser.active().id;
        self.builtin_catalog =
            p.0.join("fixture-v1/index.html")
                .canonicalize()
                .ok()
                .as_deref()
                == Some(&self.seed);
        self.profile = Some(p);
        self.cache_current_icon();
    }
    /// Re-entering a folder can restore only that exact folder's own saved tabs.
    /// Its foreground always starts blank. No reads in the new directory happen here.
    fn choose_root(&mut self, chosen: &Path) -> Result<(), String> {
        let mut fresh = Browser::from_selected_folder(chosen)?;
        if fresh.document_root() == self.browser.document_root() {
            return Ok(());
        }
        let mut previous = self.other_sessions.clone();
        if let Some(i) = previous
            .iter()
            .position(|v| v.scope() == fresh.document_root())
        {
            let saved = previous.remove(i);
            fresh.restore(saved)?;
            if fresh.active().place() != &Place::New {
                fresh.new_tab(0)?;
            }
        }
        if previous.len() >= 11 {
            return Err("This profile already has 12 local folders. Nothing was changed.".into());
        }
        previous.push(self.browser.snapshot());
        let mut settings = self.settings.clone();
        settings.compact = self.compact;
        settings.mode = if self.classic {
            Mode::Classic
        } else {
            Mode::Minimal
        };
        if let Some(profile) = &self.profile {
            let mut sessions = previous.clone();
            sessions.push(fresh.snapshot());
            profile
                .write(&ProfileFile {
                    version: 1,
                    settings: settings.clone(),
                    sessions,
                })
                .map_err(|e| {
                    format!("Could not preserve your previous folder. Nothing was changed: {e}")
                })?;
        }
        self.close_apps();
        // Swap only after validation and an optional durable save have succeeded.
        self.seed = fresh.document_root().join("index.html");
        self.builtin_catalog = self
            .profile
            .as_ref()
            .and_then(|p| p.0.join("fixture-v1").canonicalize().ok())
            .as_deref()
            == Some(fresh.document_root());
        self.explicit_folder = !self.builtin_catalog;
        #[cfg(feature = "https-lab")]
        self.new_https_scope();
        self.browser = fresh;
        self.games.clear();
        self.offline_games.clear();
        self.zoom = Default::default();
        self.other_sessions = previous;
        self.settings = settings;
        self.pending_document = None;
        self.tab_context = None;
        self.icons.clear();
        self.view = None;
        self.scene = None;
        self.clean_frame = None;
        self.document_states.clear();
        self.semantic_viewport = None;
        self.semantic_generation = self.semantic_generation.wrapping_add(1);
        self.reset_view(None);
        if let Some(ui) = self.ui.upgrade() {
            ui.set_page_image(slint::Image::default());
            ui.set_page_semantics(rows(vec![]));
        }
        self.sync_views(true);
        self.restore_content_focus();
        Ok(())
    }
    fn save(&mut self) {
        let Some(p) = self.profile.as_ref() else {
            return;
        };
        self.settings.mode = if self.classic {
            Mode::Classic
        } else {
            Mode::Minimal
        };
        self.settings.compact = self.compact;
        if self.other_sessions.len() >= 12 {
            self.notice="This profile already has 12 local fixture roots; use a separate profile to save this one.".into();
            return;
        }
        let mut sessions = self.other_sessions.clone();
        sessions.push(self.browser.snapshot());
        if let Err(e) = p.write(&ProfileFile {
            version: 1,
            settings: self.settings.clone(),
            sessions,
        }) {
            self.notice = format!("Could not save this local profile: {e}");
        }
    }
    fn cache_current_icon(&mut self) {
        let Some(key) = self.browser.active().place().path().map(Path::to_owned) else {
            return;
        };
        self.icons.retain(|(k, _)| k != &key);
        let Some(icon) = self.view.as_ref().and_then(|v| v.page.icon()) else {
            return;
        };
        let side = icon.side();
        let mut buf = SharedPixelBuffer::<slint::Rgba8Pixel>::new(side, side);
        buf.make_mut_bytes().copy_from_slice(icon.rgba());
        self.icons.push_front((key, slint::Image::from_rgba8(buf)));
        self.icons.truncate(128);
    }
    fn image_for(&self, p: &Place) -> slint::Image {
        p.path()
            .and_then(|key| {
                self.icons
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, i)| i.clone())
            })
            .unwrap_or_default()
    }
    fn remember_disclosures(&mut self) {
        self.document_states
            .retain(|(id, _, _)| self.browser.tabs.iter().any(|t| t.id == *id));
        let Some(v) = self.view.as_ref() else { return };
        let Some(path) = v.local_path() else { return };
        let owner = self.view_owner;
        if !self.browser.tabs.iter().any(|t| t.id == owner) {
            return;
        }
        self.document_states
            .retain(|(id, p, _)| *id != owner || p.as_path() != path);
        let state = (v.snapshot_disclosures(), v.snapshot_choices());
        if state.0.is_some() || state.1.is_some() {
            self.document_states
                .push_front((owner, path.to_owned(), state));
            self.document_states.truncate(64);
        }
    }
    fn reload_clean(&mut self) {
        let id = self.browser.active().id;
        if let Some(p) = self.browser.active().place().path() {
            let path = self.browser.document_root().join(p);
            self.document_states
                .retain(|(tab, p, _)| *tab != id || p != &path);
        }
        // Reload really reloads: do not immediately re-archive a previous live state.
        self.view = None;
        self.mount_selected(None);
    }
    fn reset_view(&mut self, mut v: Option<View>) {
        #[cfg(feature = "https-lab")]
        {
            self.cancel_https();
            #[cfg(target_os = "linux")]
            self.clear_stopped_projection();
            self.clear_https_error();
            self.browser.prune_active_only_web();
        }
        self.reset_completions();
        self.wheel_fraction = 0.;
        self.remember_disclosures();
        self.auxiliary = None;
        self.view_owner = self.browser.active().id;
        if let Some(next) = &mut v {
            if let Some(i) = self.document_states.iter().position(|(id, p, _)| {
                *id == self.view_owner && next.local_path() == Some(p.as_path())
            }) {
                if let Some((_, _, snapshot)) = self.document_states.remove(i) {
                    // A changed file remains a fresh document even at the same path.
                    if let Some(d) = snapshot.0.as_ref() {
                        next.restore_disclosures(d);
                    }
                    if let Some(c) = snapshot.1.as_ref() {
                        next.restore_choices(c);
                    }
                }
            }
        }
        self.find = Default::default();
        self.page_focus = Default::default();
        self.selection = Default::default();
        self.view = v;
        self.cache_current_icon();
        self.scene = None;
        self.clean_frame = None;
        self.size = (0, 0);
        self.semantic_viewport = None;
        self.semantic_generation = self.semantic_generation.wrapping_add(1);
        // No previously mounted frame or provider node may be left in an
        // empty tab (including while an evicted web tab is being restored).
        if let Some(u) = self.ui.upgrade() {
            u.set_page_image(slint::Image::default());
            u.set_page_semantics(rows(Vec::new()));
        }
        self.panel.clear();
        self.notice.clear();
        self.query.clear();
    }
    fn mount_selected(&mut self, prepared: Option<Option<View>>) {
        #[cfg(feature = "https-lab")]
        if prepared.is_none() && self.activate_deferred_https() {
            return;
        }
        let result = prepared.map_or_else(|| self.browser.mount(), Ok);
        match result {
            Ok(v) => self.reset_view(v),
            Err(_) => {
                self.reset_view(None);
                #[cfg(feature = "https-lab")]
                if self.restore_uncached_https_tab() {
                    return;
                }
                self.notice = if self.browser.active().place().web_address().is_some() {
                    "This lab page is no longer in memory. Choose Reload to request it again."
                } else {
                    "Restore the file in its original fixture folder, then choose Reload."
                }
                .into();
            }
        }
    }
    fn refresh_corner_dpi(&mut self) {
        let Some(u) = self.ui.upgrade() else { return };
        let dpi = u.window().scale_factor();
        if self.corners_scale != dpi {
            u.set_corner_masks(rows(frame::corners(dpi)));
            self.corners_scale = dpi;
        }
    }
    fn sync_views(&mut self, reset_address: bool) {
        let Some(u) = self.ui.upgrade() else { return };
        if reset_address {
            self.reset_completions();
            u.invoke_clear_classic_input();
        }
        self.refresh_corner_dpi();
        self.sync_game(&u);
        #[cfg(feature = "https-lab")]
        {
            u.set_https_lab_enabled(self.https_enabled());
            u.set_https_loading(self.https_pending());
            u.set_https_verified_address(
                self.visible_verified_https_address().unwrap_or("").into(),
            );
            self.sync_https_error(&u);
        }
        let t = self.browser.active();
        let interstitial = u.get_error_visible();
        u.set_window_title(
            self.standalone_name
                .as_ref()
                .map(|name| name.clone())
                .unwrap_or_else(|| {
                    format!(
                        "{} | Katakage",
                        if interstitial {
                            u.get_error_title().to_string()
                        } else {
                            t.title.clone()
                        }
                    )
                })
                .into(),
        );
        u.set_workspace_title(self.browser.workspace().name.clone().into());
        u.set_container_title(
            self.browser
                .containers
                .iter()
                .find(|c| c.id == t.container)
                .unwrap()
                .name
                .clone()
                .into(),
        );
        self.sync_find();
        u.set_is_new(t.place() == &Place::New && !interstitial);
        u.set_web_preview(t.place().web_address().is_some() || u.get_error_visible());
        u.set_missing_file(t.place().path().is_some() && self.view.is_none());
        u.set_collapsed(self.compact);
        u.set_classic(self.classic);
        u.set_bookmarked(self.browser.marked());
        u.set_back_enabled(t.can_back() || interstitial || u.get_https_loading());
        u.set_forward_enabled(t.can_forward() && !interstitial);
        u.set_notice(self.notice.as_str().into());
        if reset_address {
            #[cfg(feature = "https-lab")]
            if let Some(address) = self.https_error_address() {
                u.set_address(address.into());
            } else {
                u.set_address(t.address().into());
            }
            #[cfg(not(feature = "https-lab"))]
            u.set_address(t.address().into());
        }
        u.set_query(self.query.as_str().into());
        let matches: Vec<_> = self.browser.matches(&self.query).collect();
        let pinned = matches.iter().filter(|p| p.pinned).count();
        let gap = pinned > 0 && pinned < matches.len();
        u.set_tab_group_gap(gap);
        u.set_tabs(rows(
            matches
                .into_iter()
                .enumerate()
                .map(|(i, p)| {
                    #[cfg(feature = "https-lab")]
                    let deferred = self.has_deferred_https(p.id);
                    #[cfg(not(feature = "https-lab"))]
                    let deferred = false;
                    let title = if deferred {
                        "Queued HTTPS page"
                    } else {
                        &p.title
                    };
                    let icon = docbadge::make(title, &p.address());
                    TabItem {
                        id: p.id as i32,
                        title: if interstitial && p.id == t.id {
                            u.get_error_title()
                        } else {
                            title.into()
                        },
                        active: p.id == t.id,
                        icon: self.image_for(p.place()),
                        is_new: p.place() == &Place::New && !(interstitial && p.id == t.id),
                        pinned: p.pinned,
                        below_divider: gap && i >= pinned,
                        starts_group: gap && i == pinned,
                        letter: icon.letter.into(),
                        paper: icon.paper,
                        ink: icon.ink,
                    }
                })
                .collect(),
        ));
        u.set_favorites(rows(
            self.browser
                .bookmarks
                .iter()
                .take(6)
                .enumerate()
                .map(|(i, (n, p))| {
                    let icon = docbadge::make(n, &p.address());
                    Favorite {
                        id: i as i32,
                        title: n.as_str().into(),
                        short_name: docbadge::short(n).into(),
                        icon: self.image_for(p),
                        letter: icon.letter.into(),
                        paper: icon.paper,
                        ink: icon.ink,
                    }
                })
                .collect(),
        ));
        self.sync_menu();
        self.new_tab_art();
        self.paint(false);
    }
    fn restore_content_focus(&self) {
        if let Some(u) = self.ui.upgrade() {
            if u.get_error_visible() {
                u.invoke_focus_error();
            } else if self.find.opened {
                u.invoke_focus_find();
            } else if self.game_active() {
                u.invoke_focus_game();
            } else if self.view.is_none() {
                u.invoke_resume_address();
            } else {
                u.invoke_focus_page();
            }
        }
    }
    fn open_tab_context(&mut self, id: model::Id, y: f32) {
        if self
            .browser
            .tabs
            .iter()
            .any(|t| t.workspace == self.browser.workspace && t.id == id)
        {
            self.tab_context = Some(id);
            self.panel = "tab-actions".into();
            if let Some(u) = self.ui.upgrade() {
                u.set_tab_menu_y(y);
            }
            self.sync_menu();
        }
    }
    fn sync_menu(&self) {
        let Some(u) = self.ui.upgrade() else { return };
        u.set_panel(self.panel.as_str().into());
        let (title,note,items)=match self.panel.as_str(){
 "menu"=>("Katakage","",{let mut items=vec![menu("choose-document","Open local document…",false),menu("choose-folder","Open local folder…",false),menu("favorites","Bookmarks",false),menu("containers","Open in another container",false),menu("move-list","Move tab to workspace",false),menu("settings","New tab settings",false),menu("about","About Katakage",false)];if LOCAL_APPS_AVAILABLE {items.insert(3,menu("apps","Local apps",false));}if !self.explicit_folder {items.insert(2,menu("index","Open fixture index",false));}if self.browser.can_reopen(){items.insert(2,menu("reopen","Reopen closed tab",false));}if self.view.is_some(){items.push(menu("zoom-menu",&format!("Page zoom · {}%",self.zoom.percent(self.browser.active().id)),false));}items}),
 "zoom-menu"=>("Page zoom","",vec![menu("zoom-out","Smaller",false),menu("zoom-reset","Actual size · 100%",self.zoom.percent(self.browser.active().id)==100),menu("zoom-in","Larger",false)]),
 "apps"=>("Local apps",if self.browser.apps.is_empty(){"Open a local page to save it here."}else{""},{
    let mut list=Vec::new();
    if self.view.as_ref().is_some_and(|v| v.local_path().is_some()){list.push(menu("install-app","Save as local app…",false));}
    list.extend(self.browser.apps.iter().map(|a|menu(&format!("app-info:{}",a.id),&a.name,false)));list}),
 "install-app"=>("Save local app","Local files only. No system shortcut is created.",vec![
    menu("app-identity:isolated","Separate app space",self.app_dedicated),menu("app-identity:shared","Current container",!self.app_dedicated),
    menu("confirm-app","Save app",false)]),
 p if p.starts_with("app-info:")=>{
    let app=p[9..].parse::<model::Id>().ok().and_then(|id|self.browser.apps.iter().find(|a|a.id==id));
    if let Some(a)=app{(a.name.as_str(),if a.shared_container.is_some(){"Uses this browser container. Local files only."}else{"Separate local app space."},vec![
       menu(&format!("launch-app:{}",a.id),"Open app",false),menu(&format!("remove-app:{}",a.id),"Remove app",false)])}else{("App not found","",vec![])}
 },
 "tab-actions"=>{
    let target=self.browser.tabs.iter().find(|t|Some(t.id)==self.tab_context && t.workspace==self.browser.workspace);
    if let Some(t)=target {(t.title.as_str(),"",vec![menu(&format!("pin:{}",t.id),if t.pinned{"Unpin tab"}else{"Pin tab"},false),menu(&format!("close-tab:{}",t.id),"Close tab",false)])} else {("Tab","",vec![])}
 },
 "settings"=>("New tab settings","",vec![menu("minimal","Minimal",!self.classic),menu("classic","Classic",self.classic)]),
 "workspaces"=>("Workspaces","",self.browser.workspaces.iter().map(|w|menu(&format!("workspace:{}",w.id),&w.name,w.id==self.browser.workspace)).collect()),
 "move-list"=>("Move tab to workspace",if self.browser.workspaces.len()==1 {"Create a second workspace first."} else {"The tab keeps its container and history."},self.browser.workspaces.iter().filter(|w|w.id!=self.browser.workspace).map(|w|menu(&format!("move:{}",w.id),&w.name,false)).collect()),
 "containers"=>("Open in a new container tab","The current tab stays where it is.",self.browser.containers.iter().map(|c|menu(&format!("container:{}",c.id),&c.name,false)).collect()),
 "https-info"=>("Verified HTTPS connection","The certificate was verified when this page loaded. HTTPS does not verify the site's content.",vec![]),
 "extensions"=>("Extensions","No extensions installed. This local build does not run Chrome extensions.",vec![]),
 "about"=>("About Katakage","Independent local document engine. Websites and account sign-in are not supported.",vec![]),
 "favorites"=>("Bookmarks",if self.browser.bookmarks.is_empty(){"Use the bookmark button on a local page to keep it here."}else{""},self.browser.bookmarks.iter().enumerate().map(|(i,(t,_))|menu(&format!("fav:{i}"),t,false)).collect()),
 "find-tabs"=>("Find tabs","",self.browser.matches(&self.query).map(|t|menu(&format!("tab:{}",t.id),&t.title,t.id==self.browser.active().id)).collect()),
 _=>("","",vec![])};
        u.set_panel_title(title.into());
        u.set_panel_note(note.into());
        u.set_menu_items(rows(items));
    }
    fn zoom_factor(&self) -> f32 {
        f32::from(self.zoom.percent(self.browser.active().id)) / 100.
    }
    fn geometry(&self, u: &ShellWindow) -> reading_zoom::Geometry {
        reading_zoom::Geometry::new(
            u.get_viewport_width(),
            u.get_viewport_height(),
            self.zoom_factor(),
        )
    }
    fn document_point(&self, x: f32, y: f32) -> (i32, i32) {
        self.ui
            .upgrade()
            .map_or((x.floor() as i32, y.floor() as i32), |u| {
                self.geometry(&u).point(x, y)
            })
    }
    fn zoom_page(&mut self, dir: i8) {
        if self.view.is_none() {
            return;
        }
        let id = self.browser.active().id;
        if self.zoom.set(id, dir, &self.browser.tabs) {
            self.wheel_fraction = 0.;
            self.auxiliary = None;
            self.clean_frame = None;
            self.paint(false);
        }
    }
    fn paint(&mut self, scroll_only: bool) {
        let Some(u) = self.ui.upgrade() else { return };
        #[cfg(all(feature = "https-lab", target_os = "linux"))]
        if self.refresh_isolated_projection(&u) {
            return;
        }
        let Some(v) = self.view.as_ref() else { return };
        // A newly created window can paint before Winit reports its geometry.
        // Leave the previous frame alone until a real content size is known.
        let (width, height) = (u.get_viewport_width(), u.get_viewport_height());
        if !width.is_finite() || !height.is_finite() || width < 8. || height < 8. {
            return;
        }
        let geo = self.geometry(&u);
        let (w, h) = (geo.css_w, geo.css_h);
        let scale = u.window().scale_factor() * self.zoom_factor();
        if (w, h) == self.size && self.paint_scale == scale && !scroll_only && self.scene.is_some()
        {
            return;
        }
        let same_target = self.size == (w, h) && self.paint_scale == scale && self.scene.is_some();
        if !same_target {
            self.clean_frame = None;
        }
        let image_reflow = self.paint_scale != scale
            && self
                .scene
                .as_ref()
                .is_some_and(|s| s.has_responsive_images());
        if self.scene.is_none() || self.size != (w, h) || image_reflow {
            self.selection = Default::default(); // A width reflow creates a new text-position epoch.
            self.semantic_generation = self.semantic_generation.wrapping_add(1);
            self.semantic_viewport = None;
            let scene = v.layout_viewport_at_scale(w, h, scale);
            if scene.web_limit_exceeded() {
                self.notice = katakage::layout::WEB_LAYOUT_LIMIT_WARNING.into();
                u.set_notice(self.notice.as_str().into());
            } else if self.notice == katakage::layout::WEB_LAYOUT_LIMIT_WARNING {
                self.notice.clear();
                u.set_notice("".into());
            }
            self.scene = Some(scene);
            self.find.layout_changed(self.scene.as_ref());
            self.sync_find();
        }
        self.size = (w, h);
        self.paint_scale = scale;
        let s = self.scene.as_ref().unwrap();
        let t = self.browser.active();
        let off = t
            .stored_scroll()
            .or_else(|| {
                let fragment = t.place().fragment()?;
                #[cfg(feature = "https-lab")]
                if t.place().web_address().is_some() {
                    return lab_transport::decoded_fragment(fragment).and_then(|f| s.anchor(&f));
                }
                s.anchor(fragment)
            })
            .unwrap_or(t.scroll)
            .clamp(0, (s.height - h).max(0));
        self.browser.active_mut().set_scroll(off);
        let key = (self.semantic_generation, w, h, off);
        if self.semantic_viewport != Some(key) {
            let nodes = docsem::visible(s, w, h, off)
                .into_iter()
                .filter_map(|e| {
                    let rect = geo.rect(e.rect);
                    Some(DocumentSemantic {
                        id: i32::try_from(e.id).ok()?,
                        generation: self.semantic_generation,
                        left: rect.x,
                        top: rect.y,
                        w: rect.w,
                        h: rect.h,
                        name: e.name.into(),
                        detail: e.detail.into(),
                        actionable: e.kind != docsem::Kind::Heading && !e.disabled,
                        kind: e.kind.label().into(),
                        checked: e.checked,
                        disabled: e.disabled,
                    })
                })
                .collect();
            u.set_page_semantics(rows(nodes));
            self.semantic_viewport = Some(key);
        }
        // The engine can move unchanged rows rather than rasterizing every glyph on
        // every wheel tick. Never carry decorated pixels, another page or stale DPI.
        let decorated = (self.find.opened && !self.find.hits.is_empty())
            || self.selection.contents.is_some()
            || self.page_focus.id.is_some();
        let mut out = if let Some(mut frame) = self.clean_frame.take() {
            self.last_row_update = Some(frame.scroll_to(s, off));
            frame
        } else {
            self.last_row_update = None;
            Surface::render_at_scale(s, h, off, scale)
        };
        self.find.decorate(&mut out, s.height, off);
        if let Some(sel) = &self.selection.contents {
            out.mark_selection(sel, s.height, off);
        }
        self.page_focus.ring(s, &mut out, off);
        let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(out.width as u32, out.height as u32);
        buffer.make_mut_bytes().copy_from_slice(&out.bytes);
        u.set_page_image(slint::Image::from_rgb8(buffer));
        // Bound extra memory to one small/medium RGB frame per window. On a very
        // large display we still paint correctly without retaining a duplicate.
        if !decorated && out.bytes.len() <= 8 * 1024 * 1024 {
            self.clean_frame = Some(out);
        }
    }
    fn focus_step(&mut self, back: bool) -> bool {
        #[cfg(all(feature = "https-lab", target_os = "linux"))]
        if self.refreshing_isolated_projection() {
            return false;
        }
        let Some(scene) = self.scene.as_ref() else {
            return false;
        };
        let Some(view) = self.view.as_ref() else {
            return false;
        };
        let captured = self.page_focus.step(view, scene, back);
        let new = self
            .page_focus
            .reveal(scene, self.browser.active().scroll, self.size.1);
        self.browser.active_mut().set_scroll(new);
        self.paint(true);
        captured
    }
    fn activate_target(&mut self, target: ActionTarget) -> bool {
        #[cfg(all(feature = "https-lab", target_os = "linux"))]
        if self.refreshing_isolated_projection() {
            return false;
        }
        match target {
            ActionTarget::Link(href) => {
                self.nav(&href, true);
                true
            }
            ActionTarget::Choice(k) => {
                let Some(v) = self.view.as_mut() else {
                    return false;
                };
                if v.toggle_choice(k).is_err() {
                    return false;
                }
                self.scene = None;
                self.paint(false);
                true
            }
            ActionTarget::Disclosure(k) => {
                let Some(v) = self.view.as_mut() else {
                    return false;
                };
                match v.toggle_disclosure(k) {
                    Ok(_open) => {
                        self.scene = None;
                        self.paint(false);
                        true
                    }
                    Err(_) => false,
                }
            }
        }
    }
    fn background_link(&mut self, href: &str) -> bool {
        if self.standalone_name.is_some() {
            return false;
        }
        #[cfg(feature = "https-lab")]
        if let Some(done) = self.defer_https_link(href) {
            return done;
        }
        if let Err(message) = self.browser.link_in_background(href) {
            self.notice = message;
            self.sync_views(false);
            return false;
        }
        self.save();
        self.sync_views(false);
        true
    }
    fn background_focus(&mut self) -> bool {
        let href = self
            .scene
            .as_ref()
            .and_then(|s| self.page_focus.target(s))
            .and_then(|f| match f.interaction {
                katakage::layout::Interaction::Link(h) => Some(h.to_owned()),
                _ => None,
            });
        href.is_some_and(|href| self.background_link(&href))
    }
    fn radio_arrow(&mut self, back: bool) -> bool {
        let Some(scene) = self.scene.as_ref() else {
            return false;
        };
        let Some(item) = self.page_focus.target(scene) else {
            return false;
        };
        let katakage::layout::Interaction::Choice(from) = item.interaction else {
            return false;
        };
        let Some(to) = self
            .view
            .as_ref()
            .and_then(|v| v.adjacent_radio(scene, from, back))
        else {
            return false;
        };
        let Some(node) = scene
            .choices()
            .iter()
            .find(|v| v.key == to)
            .map(|v| v.node_id())
        else {
            return false;
        };
        self.page_focus.id = Some(node);
        let off = self
            .page_focus
            .reveal(scene, self.browser.active().scroll, self.size.1);
        self.browser.active_mut().set_scroll(off);
        self.activate_target(ActionTarget::Choice(to))
    }
    fn follow_focus(&mut self, only_summary: bool) -> bool {
        let Some(target) = self
            .scene
            .as_ref()
            .and_then(|s| self.page_focus.target(s))
            .map(|l| ActionTarget::from(l.interaction))
        else {
            return false;
        };
        if only_summary && matches!(target, ActionTarget::Link(_)) {
            return false;
        }
        self.activate_target(target)
    }
    fn sync_find(&self) {
        let Some(u) = self.ui.upgrade() else { return };
        u.set_finding(self.find.opened);
        u.set_find_contents(self.find.text.as_str().into());
        u.set_find_count(self.find.caption().into());
        u.set_has_hits(!self.find.hits.is_empty());
    }
    fn reveal_find(&mut self) {
        if let Some(s) = self.scene.as_ref() {
            let at = self.browser.active().scroll;
            let next = self.find.reveal(at, self.size.1, s.height);
            self.browser.active_mut().set_scroll(next);
        }
        self.sync_find();
        self.paint(true);
    }
    /// Page-only Home and End do not alter the focus or the address-field caret.
    fn scroll_edge(&mut self, bottom: bool) {
        let Some(sc) = self.scene.as_ref() else {
            return;
        };
        let target = if bottom {
            (sc.height - self.size.1).max(0)
        } else {
            0
        };
        self.wheel_fraction = 0.;
        let t = self.browser.active_mut();
        if t.scroll != target {
            t.set_scroll(target);
            self.paint(true);
        }
    }
    fn scroll(&mut self, delta: f32) {
        let Some(u) = self.ui.upgrade() else {
            return;
        };
        let dd = self.geometry(&u).delta(delta) + self.wheel_fraction;
        let steps = dd.round();
        self.wheel_fraction = dd - steps;
        if let Some(s) = self.scene.as_ref() {
            let t = self.browser.active_mut();
            let old = t.scroll;
            t.set_scroll((old - steps as i32).clamp(0, (s.height - self.size.1).max(0)));
            if old != t.scroll {
                self.paint(true)
            }
        }
    }
    fn nav(&mut self, raw: &str, link: bool) {
        #[cfg(feature = "https-lab")]
        {
            self.cancel_https();
            if link && self.follow_https(raw) {
                return;
            }
        }
        if raw.trim() == model::TIC_TAC_TOE && self.standalone_name.is_some() {
            return;
        }
        let result = self.browser.go(raw, link);
        match result {
            Ok(v) => {
                self.reset_view(v);
                self.save();
                self.sync_views(true);
                self.restore_content_focus();
            }
            Err(e) => {
                self.notice = e;
                self.sync_views(self.browser.active().place().web_address().is_some())
            }
        }
    }
    fn action(&mut self, act: &str) -> Result<(), String> {
        let u = self.ui.upgrade().ok_or("Window is closed")?;
        let mut sync_addr = false;
        let mut focus = false;
        match act {
            "tab-actions-key" => {
                let id = self.browser.active().id;
                self.open_tab_context(id, 70.);
                return Ok(());
            }
            _ if act.starts_with("pin:") => {
                let id = act[4..].parse().map_err(|_| "Unknown tab")?;
                self.browser.toggle_pin(id)?;
                self.tab_context = None;
                self.panel.clear();
                self.save();
                self.sync_views(false);
                self.restore_content_focus();
                return Ok(());
            }
            _ if act.starts_with("close-tab:") => {
                let id = act[10..].parse().map_err(|_| "Unknown tab")?;
                let was_active = self.browser.active().id == id;
                self.browser.close(id)?;
                #[cfg(feature = "https-lab")]
                self.discard_deferred_https(id);
                self.games.remove(&id);
                self.offline_games.remove(&id);
                self.document_states.retain(|(tab, _, _)| *tab != id);
                self.tab_context = None;
                self.panel.clear();
                if was_active {
                    self.mount_selected(None);
                }
                self.save();
                self.sync_views(was_active);
                self.restore_content_focus();
                if was_active && self.browser.active().place() == &Place::New {
                    u.invoke_focus_address();
                }
                return Ok(());
            }
            "apps" | "install-app" | "confirm-app" | "app-close" => {
                return self.app_command(act);
            }
            _ if act.starts_with("app-identity:")
                || act.starts_with("app-info:")
                || act.starts_with("launch-app:")
                || act.starts_with("remove-app:") =>
            {
                return self.app_command(act);
            }
            "zoom-in" | "zoom-out" | "zoom-reset" => {
                self.zoom_page(match act {
                    "zoom-in" => 1,
                    "zoom-out" => -1,
                    _ => 0,
                });
                if self.panel == "zoom-menu" {
                    self.sync_menu();
                }
                return Ok(());
            }
            "zoom-menu" => {
                if self.view.is_some() {
                    self.panel = "zoom-menu".into();
                    self.sync_menu();
                }
                return Ok(());
            }
            "find-page" => {
                if self.view.is_some() {
                    self.panel.clear();
                    self.find.opened = true;
                    self.sync_menu();
                    self.sync_find();
                    u.invoke_focus_find();
                }
                return Ok(());
            }
            "find-next" | "find-prev" => {
                if self.find.opened {
                    self.find.step(act == "find-prev");
                    self.reveal_find();
                }
                return Ok(());
            }
            "find-close" => {
                self.find = Default::default();
                self.sync_find();
                self.paint(true);
                u.invoke_focus_page();
                return Ok(());
            }
            "dismiss" => {
                self.panel.clear();
                self.query.clear();
            }
            "clear-notice" => self.notice.clear(),
            #[cfg(feature = "https-lab")]
            "https-info" => {
                if u.get_connection_info_visible() {
                    if self.panel == "https-info" {
                        self.panel.clear();
                    } else {
                        self.panel = "https-info".into();
                    }
                }
            }
            "menu" | "extensions" | "find-tabs" | "settings" | "workspaces" | "containers"
            | "favorites" | "about" | "move-list" => {
                if self.panel == act {
                    self.panel.clear();
                    self.query.clear()
                } else {
                    self.panel = act.into();
                    if act == "find-tabs" {
                        self.query.clear()
                    }
                }
            }
            "rail" => {
                self.compact = !self.compact;
                self.query.clear();
                self.panel.clear();
            }
            "new" => {
                let c = self.browser.active().container;
                self.browser.new_tab(c)?;
                self.reset_view(None);
                sync_addr = true;
                focus = true;
            }
            "next-tab" | "previous-tab" => {
                self.browser.cycle(act == "previous-tab")?;
                self.mount_selected(None);
                sync_addr = true;
                focus = self.browser.active().place() == &Place::New;
            }
            "close" => {
                let id = self.browser.active().id;
                self.browser.close(id)?;
                #[cfg(feature = "https-lab")]
                self.discard_deferred_https(id);
                self.games.remove(&id);
                self.offline_games.remove(&id);
                self.mount_selected(None);
                sync_addr = true;
                focus = self.browser.active().place() == &Place::New;
            }
            "bookmark" => {
                self.browser.bookmark();
            }
            "index" => {
                let v = self
                    .browser
                    .open_place(Place::Document(self.seed.file_name().unwrap().into()))?;
                self.reset_view(v);
                sync_addr = true;
            }
            "reopen" => {
                if !self.browser.reopen()? {
                    return Ok(());
                }
                self.mount_selected(None);
                self.save();
                self.sync_views(true);
                self.restore_content_focus();
                return Ok(());
            }
            "reload" => {
                #[cfg(feature = "https-lab")]
                if self.reload_https() {
                    return Ok(());
                }
                self.reload_clean();
                sync_addr = true;
            }
            #[cfg(feature = "https-lab")]
            "stop-https" => {
                self.stop_https_loading();
                return Ok(());
            }
            "back" | "forward" => {
                #[cfg(feature = "https-lab")]
                if act == "back" && self.stop_https_loading() {
                    return Ok(());
                }
                #[cfg(feature = "https-lab")]
                if self.leave_https_error(act == "back") {
                    return Ok(());
                }
                let direction = if act == "back" { -1 } else { 1 };
                #[cfg(feature = "https-lab")]
                if self.restore_https_history(direction) {
                    return Ok(());
                }
                let v = self.browser.travel(direction)?;
                self.reset_view(v);
                sync_addr = true;
                focus = self.browser.active().place() == &Place::New;
            }
            "minimal" | "classic" => {
                self.classic = act == "classic";
            }
            "reset-photo" => self.reset_photo()?,
            _ if act.starts_with("face:") => {
                let idx = act[5..]
                    .parse::<usize>()
                    .map_err(|_| "Unknown clock face")?;
                self.settings.face = *profile::Face::ALL.get(idx).ok_or("Unknown clock face")?;
                if self.settings.face == profile::Face::Handwritten {
                    self.settings.weight = self.settings.weight.max(400);
                }
            }
            _ if act.starts_with("format:") => {
                self.settings.time_format = match &act[7..] {
                    "0" => profile::TimeFormat::System,
                    "1" => profile::TimeFormat::Twelve,
                    "2" => profile::TimeFormat::TwentyFour,
                    _ => return Err("Unknown time format".into()),
                };
            }
            _ => {
                let (k, id) = act.split_once(':').ok_or("Unknown command.")?;
                let mut mounted = None;
                if k == "add-container" {
                    mounted = Some(self.browser.new_container_copy(id)?);
                } else if k == "add-workspace" {
                    self.browser.new_workspace(id)?;
                } else {
                    let id: u64 = id.parse().map_err(|_| "Unknown item.")?;
                    match k {
                        "workspace" => self.browser.switch(id)?,
                        "move" => self.browser.move_active(id)?,
                        "container" => {
                            mounted = Some(self.browser.other_container(id)?);
                        }
                        "tab" => self.browser.select(id)?,
                        "fav" => {
                            let p = self
                                .browser
                                .bookmarks
                                .get(id as usize)
                                .ok_or("Bookmark not found.")?
                                .1
                                .clone();
                            mounted = Some(self.browser.open_place(p)?);
                        }
                        _ => return Err("Unknown command.".into()),
                    }
                }
                self.mount_selected(mounted);
                sync_addr = true;
                focus = self.browser.active().place() == &Place::New;
            }
        }
        if !matches!(
            act,
            "dismiss"
                | "clear-notice"
                | "menu"
                | "extensions"
                | "find-tabs"
                | "settings"
                | "workspaces"
                | "containers"
                | "favorites"
                | "move-list"
                | "about"
        ) {
            self.save();
        }
        self.sync_views(sync_addr);
        if act == "dismiss" || (sync_addr && !focus) {
            self.restore_content_focus();
        }
        if focus {
            u.invoke_focus_address();
        }
        Ok(())
    }
    fn handle(&mut self, action: &str) {
        if let Err(e) = self.action(action) {
            self.notice = e;
            self.sync_views(false);
        }
    }
}
fn wire(u: &ShellWindow, a: &Rc<RefCell<App>>) {
    wire_with_picker(u, a, Rc::new(picker::SystemPicker));
}
fn wire_with_picker(
    u: &ShellWindow,
    a: &Rc<RefCell<App>>,
    document_picker: Rc<dyn picker::DocumentPicker>,
) {
    u.global::<ShellFaces>().on_for_content(|text| {
        // The pinned software renderer picks one family for a TextInput; an imported
        // fallback alone is not sufficient. Keep the approved Latin metrics elsewhere.
        if text
            .chars()
            .any(|c| matches!(c as u32, 0x3000..=0x31ff | 0x3400..=0x9fff | 0xff61..=0xff9f))
        {
            "Katakage Local Japanese".into()
        } else {
            "Inter".into()
        }
    });
    let s = a.clone();
    u.on_action(move |cmd| {
        if s.borrow().standalone_name.is_some()
            && !matches!(
                cmd.as_str(),
                "reload"
                    | "back"
                    | "forward"
                    | "find-page"
                    | "zoom-in"
                    | "zoom-out"
                    | "zoom-reset"
                    | "find-next"
                    | "find-prev"
                    | "find-close"
                    | "app-close"
                    | "clear-notice"
            )
        {
            return;
        }
        if cmd.as_str() == "choose-document" {
            picker::launch(&s, document_picker.as_ref(), picker::Kind::Document);
        } else if cmd.as_str() == "choose-folder" {
            picker::launch(&s, document_picker.as_ref(), picker::Kind::Folder);
        } else if cmd.as_str() == "choose-photo" {
            newtab::choose_photo(&s)
        } else {
            s.borrow_mut().handle(cmd.as_str())
        }
    });
    let s = a.clone();
    u.on_axis(move |k, v| s.borrow_mut().font_axis(k.as_str(), v));
    let s = a.clone();
    u.on_save_axis(move || s.borrow_mut().save());
    let s = a.clone();
    u.on_open_address(move |v| s.borrow_mut().nav(v.as_str(), false));
    let game = a.clone();
    u.on_game_play(move |i| game.borrow_mut().play_game(i));
    let game = a.clone();
    #[cfg(feature = "https-lab")]
    {
        let owner = a.clone();
        u.on_error_command(move |command| owner.borrow_mut().https_error_command(command.as_str()));
    }
    u.on_game_reset(move || {
        let mut a = game.borrow_mut();
        if let Some(u) = a.ui.upgrade() {
            a.restart_game(&u);
        }
    });
    let s = a.clone();
    u.on_edit_location(move |q, source| s.borrow_mut().edit_location(q.as_str(), source));
    let s = a.clone();
    u.on_step_completion(move |back| s.borrow_mut().step_completion(back));
    let s = a.clone();
    u.on_dismiss_completions(move || s.borrow_mut().reset_completions());
    let s = a.clone();
    u.on_submit_location(move |text, source| {
        s.borrow_mut()
            .accept_completion(None, text.as_str(), source)
    });
    let s = a.clone();
    u.on_pick_completion(move |i, origin| {
        if i >= 0 {
            s.borrow_mut()
                .accept_completion(Some(i as usize), "", origin)
        }
    });

    let s = a.clone();
    u.on_tab_context(move |id, y| s.borrow_mut().open_tab_context(id as u64, y));
    let s = a.clone();
    u.on_focus_step(move |back| s.borrow_mut().focus_step(back));
    let s = a.clone();
    u.on_follow_focus(move |summary| s.borrow_mut().follow_focus(summary));
    let s = a.clone();
    u.on_activate_semantic(move |generation, id| {
        let mut b = s.borrow_mut();
        if generation != b.semantic_generation || id < 0 || !b.panel.is_empty() {
            return false;
        }
        let Some(sc) = b.scene.as_ref() else {
            return false;
        };
        let off = b.browser.active().scroll;
        if !docsem::visible(sc, b.size.0, b.size.1, off)
            .iter()
            .any(|e| e.id == id as usize && e.kind != docsem::Kind::Heading && !e.disabled)
        {
            return false;
        }
        let action = sc
            .keyboard_items()
            .into_iter()
            .find(|x| x.id == id as usize)
            .map(|x| ActionTarget::from(x.interaction));
        action.is_some_and(|target| b.activate_target(target))
    });
    let s = a.clone();
    u.on_background_focused(move || s.borrow_mut().background_focus());
    let s = a.clone();
    u.on_select_tab(move |id| s.borrow_mut().handle(&format!("tab:{id}")));
    let s = a.clone();
    u.on_close_tab(move |id| s.borrow_mut().handle(&format!("close-tab:{id}")));
    let s = a.clone();
    u.on_choose_favorite(move |id| s.borrow_mut().handle(&format!("fav:{id}")));
    let s = a.clone();
    u.on_find_text(move |val| {
        let mut app = s.borrow_mut();
        let App { find, scene, .. } = &mut *app;
        find.edit(val.as_str(), scene.as_ref());
        app.reveal_find();
    });
    let s = a.clone();
    u.on_filter_tabs(move |v| {
        let mut b = s.borrow_mut();
        b.query = v.to_string();
        b.sync_views(false)
    });
    let s = a.clone();
    u.on_auxiliary_link(move |down, x, y| {
        let mut b = s.borrow_mut();
        let (x, y) = b.document_point(x, y);
        let hit = b
            .scene
            .as_ref()
            .and_then(|sc| sc.hit(x, y + b.browser.active().scroll))
            .map(str::to_owned);
        if down {
            b.auxiliary = hit.map(|s| (x, y, s));
            return;
        }
        let Some((sx, sy, old)) = b.auxiliary.take() else {
            return;
        };
        if (x - sx).abs().max((y - sy).abs()) >= 4 || hit.as_deref() != Some(&old) {
            return;
        }
        #[cfg(all(feature = "https-lab", target_os = "linux"))]
        if b.refreshing_isolated_projection() {
            return;
        }
        b.background_link(&old);
    });
    let s = a.clone();
    u.on_page_pointer(move |phase, x, y| {
        let mut b = s.borrow_mut();
        #[cfg(all(feature = "https-lab", target_os = "linux"))]
        if b.refreshing_isolated_projection() {
            return;
        }
        let (x, y) = b.document_point(x, y);
        let scroll = b.browser.active().scroll;
        let App {
            scene, selection, ..
        } = &mut *b;
        let Some(sc) = scene.as_ref() else { return };
        match phase {
            0 => {
                let dirty = selection.contents.is_some();
                selection.down(sc, x, y, scroll);
                if dirty {
                    b.paint(true);
                }
            }
            1 => {
                if selection.update(sc, x, y, scroll) {
                    b.paint(true);
                }
            }
            2 => {
                let dirty = selection.update(sc, x, y, scroll);
                let follow = selection.release();
                let hit = follow
                    .then(|| sc.interactive_at(x, y + scroll).map(ActionTarget::from))
                    .flatten();
                if let Some(h) = hit {
                    let control = match &h {
                        ActionTarget::Disclosure(k) => {
                            Some(katakage::layout::Interaction::Disclosure(*k))
                        }
                        ActionTarget::Choice(k) => Some(katakage::layout::Interaction::Choice(*k)),
                        ActionTarget::Link(_) => None,
                    };
                    if let Some(c) = control {
                        b.page_focus.id = sc
                            .keyboard_items()
                            .into_iter()
                            .find(|f| f.interaction == c)
                            .map(|f| f.id);
                    }
                    b.activate_target(h);
                } else if dirty {
                    b.paint(true);
                }
            }
            4 => {
                // TouchArea emits double-click before the corresponding pointer-up.
                // Consume that release without firing an underlying action.
                if sc.interactive_at(x, y + scroll).is_some() {
                    return;
                }
                selection.cancel();
                let next = sc.word_at(x, y + scroll);
                if selection.contents != next {
                    selection.contents = next;
                    b.paint(true);
                }
            }
            _ => selection.cancel(),
        }
    });
    let s = a.clone();
    u.on_select_document_text(move || {
        let mut b = s.borrow_mut();
        if !b.panel.is_empty() || b.browser.active().place() == &Place::New {
            return false;
        }
        let Some(next) = b.scene.as_ref().and_then(|scene| scene.select_all_text()) else {
            return false;
        };
        b.selection.cancel();
        if b.selection.contents.as_ref() != Some(&next) {
            b.selection.contents = Some(next);
            b.paint(true);
        }
        true
    });
    let s = a.clone();
    u.on_selection_text(move || {
        s.borrow()
            .selection
            .contents
            .as_ref()
            .map(|s| s.text.as_str().into())
            .unwrap_or_default()
    });
    let s = a.clone();
    u.on_clear_selection(move || {
        let mut b = s.borrow_mut();
        let had = b.selection.contents.take().is_some();
        b.selection.cancel();
        if had {
            b.paint(true);
        }
        had
    });
    let s = a.clone();
    u.on_scroll_document(move |d| s.borrow_mut().scroll(d));
    let s = a.clone();
    u.on_document_edge(move |bottom| s.borrow_mut().scroll_edge(bottom));
    let s = a.clone();
    u.on_radio_arrow(move |back| s.borrow_mut().radio_arrow(back));
    let s = a.clone();
    u.on_resize_page(move || {
        let w = Rc::downgrade(&s);
        Timer::single_shot(Duration::from_millis(12), move || {
            if let Some(s) = w.upgrade() {
                let mut app = s.borrow_mut();
                app.refresh_corner_dpi();
                app.new_tab_art();
                app.paint(false)
            }
        });
    });
}
fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    #[cfg(all(feature = "https-lab", target_os = "linux"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--https-isolated-renderer-smoke")) {
        let port = args
            .next()
            .and_then(|n| n.to_str().and_then(|s| s.parse::<u16>().ok()))
            .ok_or("Missing isolated renderer fixture port.")?;
        let ca = PathBuf::from(args.next().ok_or("Missing owned HTTPS CA.")?);
        let out = PathBuf::from(
            args.next()
                .ok_or("Missing isolated renderer output directory.")?,
        );
        if args.next().is_some() {
            return Err("Usage: --https-isolated-renderer-smoke PORT CA OUT".into());
        }
        return lab_render_process::owned_verification(port, &ca, &out);
    }
    #[cfg(all(feature = "https-lab", target_os = "linux"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--https-isolated-renderer")) {
        let port = args
            .next()
            .and_then(|n| n.to_str().and_then(|s| s.parse::<u16>().ok()))
            .ok_or("Missing isolated renderer origin port.")?;
        if args.next().is_some() {
            return Err("The isolated renderer accepts only one fixture port.".into());
        }
        return lab_render_process::run_worker(port)
            .map_err(|e| format!("The isolated renderer ended: {e}"));
    }
    #[cfg(all(feature = "https-lab", target_os = "linux"))]
    if let Some(mode @ ("--https-linux-broker-probe" | "--https-linux-broker-child-probe")) =
        first.as_deref().and_then(|a| a.to_str())
    {
        let port = args
            .next()
            .and_then(|v| v.to_str()?.parse::<u16>().ok())
            .ok_or("Missing owned endpoint port.")?;
        if args.next().is_some() {
            return Err("The fixed endpoint probe accepts only its own loopback port.".into());
        }
        if mode == "--https-linux-broker-child-probe" {
            return lab_socketbroker::owned_probe_child(port)
                .map_err(|e| format!("The endpoint worker failed closed: {e}"));
        }
        return lab_socketbroker::owned_probe_port(port);
    }
    #[cfg(all(feature = "https-lab", target_os = "linux"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--https-linux-policy-probe")) {
        let role = args.next().ok_or("Missing owned policy probe role.")?;
        let transport = match role.to_str() {
            Some("transport") => true,
            Some("no-tcp") => false,
            _ => return Err("Invalid owned policy probe role.".into()),
        };
        let sentinel = PathBuf::from(args.next().ok_or("Missing owned policy fixture.")?);
        let mut port = || {
            args.next()
                .and_then(|n| n.to_str().and_then(|s| s.parse::<u16>().ok()))
                .ok_or("Invalid owned policy fixture port.")
        };
        let (allowed, denied) = (port()?, port()?);
        if args.next().is_some() {
            return Err("Unexpected owned policy probe argument.".into());
        }
        return lab_linux_sandbox::owned_policy_probe(&sentinel, allowed, denied, transport)
            .map_err(|e| format!("The Linux OS policy probe did not pass: {e}"));
    }
    #[cfg(all(feature = "https-lab", target_os = "linux"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--https-fixture-brokered-transport")) {
        if args.next().is_some() {
            return Err(
                "The fixed endpoint transport accepts no command-line configuration.".into(),
            );
        }
        return lab_process::run_brokered_worker()
            .map_err(|e| format!("The fixed endpoint transport ended: {e}"));
    }
    #[cfg(feature = "https-lab")]
    if first.as_deref() == Some(std::ffi::OsStr::new("--https-fixture-transport")) {
        if args.next().is_some() {
            return Err("The test transport accepts no command-line configuration.".into());
        }
        // Return before any profile lookup, desktop toolkit or window launch.
        return lab_process::run_worker().map_err(|_| "The test transport ended.".into());
    }
    if matches!(
        first.as_deref().and_then(|v| v.to_str()),
        Some("--help" | "-h")
    ) {
        println!("Katakage desktop · local-fixture preview\nUsage: katakage-desktop [fixture.html]\n       katakage-desktop --smoke OUTPUT_DIR [fixture.html]\nNew tab: Ctrl/Cmd+T   Address: Ctrl/Cmd+L   Find tabs: Ctrl/Cmd+K");
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-game-provider")) {
        return native_game_probe::run(&PathBuf::from(
            args.next()
                .ok_or("--native-game-provider needs a new output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-folder-driver")) {
        return native_folder_probe::run(&PathBuf::from(
            args.next()
                .ok_or("--native-folder-driver requires an empty output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-choice-provider")) {
        return native_choice_probe::run(&PathBuf::from(
            args.next()
                .ok_or("--native-choice-provider requires a new output directory")?,
        ));
    }
    #[cfg(any(target_os = "windows", feature = "qa-local-apps"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--apps-smoke")) {
        return smoke::local_apps(&PathBuf::from(
            args.next()
                .ok_or("--apps-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--zoom-smoke")) {
        return smoke::reading_zoom(&PathBuf::from(
            args.next()
                .ok_or("--zoom-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--scroll-smoke")) {
        return smoke::wheel_scroll(&PathBuf::from(
            args.next()
                .ok_or("--scroll-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--offline-game-smoke")) {
        let out = PathBuf::from(
            args.next()
                .ok_or("--offline-game-smoke OUT [--require-offline]")?,
        );
        let require = args.next().as_deref() == Some(std::ffi::OsStr::new("--require-offline"));
        return smoke::offline_game_check::run(&out, require);
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--game-smoke")) {
        return smoke::tictactoe(&PathBuf::from(
            args.next()
                .ok_or("--game-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--folder-smoke")) {
        return smoke::folders(&PathBuf::from(
            args.next()
                .ok_or("--folder-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--choice-smoke")) {
        return smoke::choices(&PathBuf::from(
            args.next()
                .ok_or("--choice-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--semantic-smoke")) {
        return smoke::semantics(&PathBuf::from(
            args.next()
                .ok_or("--semantic-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--chooser-smoke")) {
        return smoke::chooser(&PathBuf::from(
            args.next()
                .ok_or("--chooser-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--address-smoke")) {
        return smoke::address(&PathBuf::from(
            args.next()
                .ok_or("--address-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--tab-smoke")) {
        return smoke::tabs(&PathBuf::from(
            args.next().ok_or("--tab-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--disclosure-smoke")) {
        return smoke::disclosure(&PathBuf::from(
            args.next()
                .ok_or("--disclosure-smoke needs an output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--selection-smoke")) {
        return smoke::selection(&PathBuf::from(
            args.next()
                .ok_or("--selection-smoke needs an output folder")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--dpi-smoke")) {
        return smoke::dpi(&PathBuf::from(
            args.next().ok_or("--dpi-smoke needs an output folder")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-field-driver")) {
        return native_probe::field_driver(&PathBuf::from(
            args.next()
                .ok_or("--native-field-driver needs a fresh output folder")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-a11y-driver")) {
        return native_probe::accessibility_driver(&PathBuf::from(
            args.next()
                .ok_or("--native-a11y-driver needs a fresh output folder")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-chooser-driver")) {
        return native_probe::chooser_driver(&PathBuf::from(
            args.next()
                .ok_or("--native-chooser-driver needs a fresh output folder")?,
        ));
    }
    #[cfg(feature = "qa-local-apps")]
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-apps-smoke")) {
        return native_apps_probe::run(&PathBuf::from(
            args.next()
                .ok_or("--native-apps-smoke needs a new output directory")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--window-chrome-smoke")) {
        return smoke::window_chrome::run(&PathBuf::from(
            args.next()
                .ok_or("use a fresh window chrome output folder")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-window-commands-smoke")) {
        return native_probe::window_controls::component_commands(&PathBuf::from(
            args.next()
                .ok_or("use a fresh native controls output folder")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-window-controls-driver")) {
        return native_probe::window_controls::run(&PathBuf::from(
            args.next()
                .ok_or("use a fresh window control output folder")?,
        ));
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-game-window-smoke")) {
        let out = PathBuf::from(
            args.next()
                .ok_or("--native-game-window-smoke needs a new output directory")?,
        );
        return native_probe::game::run(&out);
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--native-window-smoke")) {
        let out = PathBuf::from(
            args.next()
                .ok_or("--native-window-smoke needs an output folder")?,
        );
        return native_probe::run(&out);
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--document-smoke")) {
        let out = PathBuf::from(
            args.next()
                .ok_or("--document-smoke needs an output folder")?,
        );
        return smoke::document(&out);
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--visual-audit")) {
        let out = PathBuf::from(args.next().ok_or("--visual-audit needs an output folder")?);
        return smoke::visual(&out);
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--smoke")) {
        let dir = PathBuf::from(args.next().ok_or("--smoke requires an output directory")?);
        let seed = args
            .next()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("fixtures/index.html"));
        return smoke::run(&seed, &dir);
    }
    #[cfg(all(feature = "https-lab", target_os = "linux"))]
    if let Some(
        mode @ ("--https-isolated-lab-smoke"
        | "--https-isolated-lab-native-smoke"
        | "--https-isolated-lab-certificate-smoke"
        | "--https-isolated-lab-native-certificate-smoke"),
    ) = first.as_deref().and_then(|s| s.to_str())
    {
        let port = args
            .next()
            .and_then(|v| v.to_str()?.parse::<u16>().ok())
            .ok_or("Isolated browser verification needs PORT ABSOLUTE_CA_PEM OUT")?;
        let ca = PathBuf::from(args.next().ok_or("Missing owned HTTPS CA.")?);
        let out = PathBuf::from(
            args.next()
                .ok_or("Missing isolated browser output directory.")?,
        );
        if args.next().is_some() {
            return Err("Isolated browser verification needs PORT ABSOLUTE_CA_PEM OUT".into());
        }
        return smoke::https_lab::run(
            port,
            &ca,
            &out,
            matches!(
                mode,
                "--https-isolated-lab-native-smoke"
                    | "--https-isolated-lab-native-certificate-smoke"
            ),
            if mode.contains("-certificate-") {
                smoke::https_lab::Scenario::IsolatedCertificate
            } else {
                smoke::https_lab::Scenario::Isolated
            },
        );
    }
    #[cfg(all(feature = "https-lab", target_os = "linux"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--https-isolated-lab")) {
        let port = args
            .next()
            .and_then(|v| v.to_str()?.parse::<u16>().ok())
            .ok_or("--https-isolated-lab PORT ABSOLUTE_CA_PEM")?;
        let ca = PathBuf::from(
            args.next()
                .ok_or("--https-isolated-lab PORT ABSOLUTE_CA_PEM")?,
        );
        if args.next().is_some() {
            return Err("--https-isolated-lab PORT ABSOLUTE_CA_PEM".into());
        }
        return lab_session::manual_isolated(port, &ca);
    }
    #[cfg(feature = "https-lab")]
    if first.as_deref() == Some(std::ffi::OsStr::new("--https-lab")) {
        let port = args
            .next()
            .and_then(|v| v.to_str()?.parse::<u16>().ok())
            .ok_or("--https-lab PORT ABSOLUTE_CA_PEM")?;
        let ca = PathBuf::from(args.next().ok_or("--https-lab PORT ABSOLUTE_CA_PEM")?);
        if args.next().is_some() {
            return Err("--https-lab PORT ABSOLUTE_CA_PEM".into());
        }
        return lab_session::manual(port, &ca);
    }
    #[cfg(feature = "https-lab")]
    if let Some(
        mode @ ("--https-lab-smoke"
        | "--https-lab-native-smoke"
        | "--https-lab-certificate-smoke"
        | "--https-lab-network-smoke"
        | "--https-lab-timeout-smoke"
        | "--https-lab-http-smoke"
        | "--https-lab-native-http-smoke"
        | "--https-lab-dns-smoke"
        | "--https-lab-native-dns-smoke"
        | "--https-lab-large-smoke"
        | "--https-lab-disabled-smoke"),
    ) = first.as_deref().and_then(|s| s.to_str())
    {
        let port = args
            .next()
            .and_then(|v| v.to_str()?.parse::<u16>().ok())
            .ok_or("HTTPS lab verification needs PORT ABSOLUTE_CA_PEM OUT")?;
        let ca = PathBuf::from(args.next().ok_or("Missing test CA.")?);
        let out = PathBuf::from(args.next().ok_or("Missing test output folder.")?);
        let dns_port = if matches!(
            mode,
            "--https-lab-dns-smoke" | "--https-lab-native-dns-smoke"
        ) {
            Some(
                args.next()
                    .and_then(|v| v.to_str()?.parse::<u16>().ok())
                    .ok_or("Missing owned DNS fixture port.")?,
            )
        } else {
            None
        };
        if args.next().is_some() {
            return Err("HTTPS lab verification needs PORT ABSOLUTE_CA_PEM OUT and DNS_PORT only for the DNS scenario".into());
        }
        return smoke::https_lab::run(
            port,
            &ca,
            &out,
            matches!(
                mode,
                "--https-lab-native-smoke"
                    | "--https-lab-native-http-smoke"
                    | "--https-lab-native-dns-smoke"
            ),
            match mode {
                "--https-lab-certificate-smoke" => smoke::https_lab::Scenario::Certificate,
                "--https-lab-network-smoke" => smoke::https_lab::Scenario::Network,
                "--https-lab-timeout-smoke" => smoke::https_lab::Scenario::Timeout,
                "--https-lab-http-smoke" | "--https-lab-native-http-smoke" => {
                    smoke::https_lab::Scenario::Http
                }
                "--https-lab-dns-smoke" | "--https-lab-native-dns-smoke" => {
                    smoke::https_lab::Scenario::Dns(
                        dns_port.ok_or("Missing owned DNS fixture port.")?,
                    )
                }
                "--https-lab-large-smoke" => smoke::https_lab::Scenario::Large,
                "--https-lab-disabled-smoke" => smoke::https_lab::Scenario::Disabled,
                _ => smoke::https_lab::Scenario::Article,
            },
        );
    }
    #[cfg(all(feature = "https-lab", target_os = "linux"))]
    if first.as_deref() == Some(std::ffi::OsStr::new("--https-isolated-lab-bench")) {
        let port = args
            .next()
            .and_then(|v| v.to_str()?.parse::<u16>().ok())
            .ok_or("Isolated HTTPS benchmark needs PORT ABSOLUTE_CA_PEM FRESH_OUTPUT_DIR")?;
        let ca = PathBuf::from(args.next().ok_or("Missing test CA.")?);
        let out = PathBuf::from(args.next().ok_or("Missing test output folder.")?);
        if args.next().is_some() {
            return Err("Isolated HTTPS benchmark needs three arguments.".into());
        }
        return smoke::https_bench::run_isolated(port, &ca, &out);
    }
    #[cfg(feature = "https-lab")]
    if first.as_deref() == Some(std::ffi::OsStr::new("--https-lab-bench")) {
        let port = args
            .next()
            .and_then(|v| v.to_str()?.parse::<u16>().ok())
            .ok_or("HTTPS benchmark needs PORT ABSOLUTE_CA_PEM FRESH_OUTPUT_DIR")?;
        let ca = PathBuf::from(args.next().ok_or("Missing test CA.")?);
        let out = PathBuf::from(args.next().ok_or("Missing test output folder.")?);
        if args.next().is_some() {
            return Err("HTTPS benchmark needs three arguments.".into());
        }
        return smoke::https_bench::run(port, &ca, &out);
    }
    let mut path = None;
    let mut profile = Profile::default_location();
    let mut arg = first;
    while let Some(v) = arg {
        if v == "--profile" {
            profile = Some(Profile(PathBuf::from(
                args.next().ok_or("--profile requires a directory")?,
            )))
        } else if v == "--fixture" {
            path = Some(PathBuf::from(
                args.next().ok_or("--fixture requires a local HTML file")?,
            ))
        } else if v.to_string_lossy().starts_with('-') {
            return Err("Unrecognized option. Use --help.".into());
        } else if path.is_none() {
            path = Some(PathBuf::from(v))
        } else {
            return Err("Expected one fixture HTML file.".into());
        }
        arg = args.next();
    }
    let seed = if let Some(p) = &path {
        p.clone()
    } else if Path::new("fixtures/index.html").is_file() {
        PathBuf::from("fixtures/index.html")
    } else {
        profile
            .as_ref()
            .ok_or(
                "Cannot determine a profile directory; pass --profile DIR or a local HTML file.",
            )?
            .built_in()?
    };
    let (ui, _app) = open_native(&seed, profile, path.is_some())?;
    ui.run().map_err(|e| e.to_string())
}
/// Shared by the actual application and the opt-in native window test. Selecting a different
/// renderer or an off-screen backend for this path would invalidate its results.
fn open_native(
    seed: &Path,
    profile: Option<Profile>,
    explicit: bool,
) -> Result<(ShellWindow, Rc<RefCell<App>>), String> {
    open_native_with_picker(seed, profile, explicit, Rc::new(picker::SystemPicker))
}
/// The probe can observe what the real platform dialog returned; ordinary launch
/// always uses SystemPicker directly. Neither path bypasses the scoped loader.
fn open_native_with_picker(
    seed: &Path,
    profile: Option<Profile>,
    explicit: bool,
    picker: Rc<dyn picker::DocumentPicker>,
) -> Result<(ShellWindow, Rc<RefCell<App>>), String> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .select()
        .map_err(|e| e.to_string())?;
    let ui = ShellWindow::new().map_err(|e| e.to_string())?;
    window_chrome::install(&ui);
    let a = Rc::new(RefCell::new(App::new(&ui, seed, explicit)?));
    if let Some(p) = profile {
        a.borrow_mut().bind_profile(p, explicit);
    }
    wire_with_picker(&ui, &a, picker);
    a.borrow_mut().sync_views(true);
    newtab::start_clock(&a);
    ui.show().map_err(|e| e.to_string())?;
    if a.borrow().browser.active().place() == &Place::New {
        ui.invoke_focus_address();
    } else if a.borrow().game_active() {
        ui.invoke_focus_game();
    }
    let saved_photo = {
        let b = a.borrow();
        b.profile
            .as_ref()
            .and_then(|p| b.settings.photo_name.as_ref().map(|_| p.photo()))
    };
    if let Some(p) = saved_photo {
        newtab::load_photo(&a, p, true);
    }
    let weak = Rc::downgrade(&a);
    ui.window().on_close_requested(move || {
        if let Some(a) = weak.upgrade() {
            let mut app = a.borrow_mut();
            app.close_apps();
            app.save();
        }
        slint::CloseRequestResponse::HideWindow
    });
    Ok((ui, a))
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Katakage: {e}");
        std::process::exit(1)
    }
}
