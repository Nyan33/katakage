//! Coordinates the optional lab without performing network I/O on the UI thread.
use super::{
    lab_error::ErrorPage,
    lab_preparation::{self, Arrival, Layout, Target},
    lab_process::{ProcessMemory, TransportLifecycle, TransportProcess},
    lab_transport::{Article, Error, Failure, Origin, Partition},
    model, App, ComponentHandle, Profile, Timer,
};
use std::{
    cell::RefCell,
    fs,
    io::Read,
    path::Path,
    rc::{Rc, Weak},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
        Arc, Condvar, Mutex,
    },
    thread,
    time::Duration,
};
use url::Url;

type LoadResult = Result<Arrival, Failure>;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    Portable,
    #[cfg(target_os = "linux")]
    Isolated,
}
enum Load {
    Network(Url),
    Retained(Article),
    Reflow(Article, katakage::view::View),
}
struct Job {
    load: Load,
    partition: Partition,
    viewport: Option<Target>,
    current: Option<(String, i32)>,
    preparing: Arc<AtomicBool>,
    canceled: Arc<AtomicBool>,
    reply: Sender<LoadResult>,
}
#[derive(Default)]
struct Queue {
    latest: Option<Job>,
    memory_request: Option<Sender<Option<ProcessMemory>>>,
    fixture_observer: Option<(bool, Sender<Option<u32>>)>,
    stop: bool,
}
type Shared = Arc<(Mutex<Queue>, Condvar)>;
struct Worker {
    queue: Shared,
    #[cfg(target_os = "linux")]
    lane: Lane,
    origin: Origin,
    task: Option<thread::JoinHandle<bool>>,
}
impl Worker {
    fn new(process: TransportProcess, ca: Arc<[u8]>, lane: Lane) -> Result<Self, String> {
        #[cfg(not(target_os = "linux"))]
        let _ = lane;
        let origin = process.origin();
        let mut transport = TransportLifecycle::new(process, ca);
        let queue: Shared = Default::default();
        let shared = queue.clone();
        let task = thread::Builder::new()
            .name("katakage-https-fixture".into())
            .spawn(move || loop {
                let (state, event) = &*shared;
                let guard = state.lock().unwrap_or_else(|e| e.into_inner());
                let mut guard = event
                    .wait_while(guard, |q| {
                        q.latest.is_none()
                            && q.memory_request.is_none()
                            && q.fixture_observer.is_none()
                            && !q.stop
                    })
                    .unwrap_or_else(|e| e.into_inner());
                if guard.stop {
                    drop(guard);
                    return transport.stop();
                }
                if let Some(observer) = guard.memory_request.take() {
                    drop(guard);
                    let _ = observer.send(transport.memory());
                    continue;
                }
                if let Some((retire, observer)) = guard.fixture_observer.take() {
                    drop(guard);
                    let generation = if retire {
                        transport.retire_for_fixture()
                    } else {
                        Some(transport.generation())
                    };
                    let _ = observer.send(generation);
                    continue;
                }
                let Some(job) = guard.latest.take() else {
                    continue;
                };
                drop(guard);
                if !job.canceled.load(Ordering::Acquire) {
                    let Job {
                        load,
                        partition,
                        viewport,
                        current,
                        preparing,
                        canceled,
                        reply,
                    } = job;
                    let ready = match load {
                        #[cfg(target_os = "linux")]
                        Load::Network(target) if lane == Lane::Isolated => transport
                            .load_packet(target, partition, &canceled)
                            .and_then(|packet| {
                                let at = packet.url.clone();
                                let view = viewport.ok_or_else(|| Failure {
                                    at: at.clone(),
                                    reason: Error::LayoutLimit,
                                })?;
                                let scroll = current
                                    .as_ref()
                                    .filter(|(url, _)| url == at.as_str())
                                    .map(|(_, y)| *y);
                                super::lab_render_process::project_article(
                                    origin,
                                    Arc::new(packet),
                                    at,
                                    view,
                                    scroll,
                                    &canceled,
                                )
                            })
                            .map(|a| (a, None)),
                        #[cfg(target_os = "linux")]
                        Load::Retained(article) | Load::Reflow(article, _)
                            if lane == Lane::Isolated =>
                        {
                            let at = article.url.clone();
                            let fail = |reason| Failure {
                                at: at.clone(),
                                reason,
                            };
                            (|| {
                                let view = viewport.ok_or_else(|| fail(Error::LayoutLimit))?;
                                let scroll = current
                                    .as_ref()
                                    .filter(|(url, _)| url == at.as_str())
                                    .map(|(_, y)| *y);
                                let (packet, projection, _) = article
                                    .isolated_parts()
                                    .ok_or_else(|| fail(Error::WorkerUnavailable))?;
                                if projection.fits(
                                    view.w,
                                    view.h,
                                    view.scale,
                                    scroll.unwrap_or(projection.offset()),
                                ) && packet.url == article.url
                                {
                                    return Ok((article, None));
                                }
                                super::lab_render_process::project_article(
                                    origin,
                                    packet.clone(),
                                    at.clone(),
                                    view,
                                    scroll,
                                    &canceled,
                                )
                                .map(|a| (a, None))
                            })()
                        }
                        Load::Network(target) => transport
                            .load(target, partition, &canceled)
                            .map(|a| (a, None)),
                        Load::Retained(article) => Ok((article, None)),
                        Load::Reflow(a, view) => Ok((a, Some(view))),
                    };
                    let result = ready.and_then(|(article, view)| {
                        preparing.store(true, Ordering::Release);
                        let arrival =
                            lab_preparation::prepare(article, view, viewport, current, &canceled);
                        preparing.store(false, Ordering::Release);
                        arrival
                    });
                    let _ = reply.send(result);
                }
            })
            .map_err(|_| "Cannot start the HTTPS lab worker.")?;
        Ok(Self {
            queue,
            #[cfg(target_os = "linux")]
            lane,
            origin,
            task: Some(task),
        })
    }
    fn sample_memory(&self) -> Option<ProcessMemory> {
        let (reply, result) = mpsc::channel();
        let (state, event) = &*self.queue;
        state.lock().ok()?.memory_request = Some(reply);
        event.notify_one();
        result
            .recv_timeout(Duration::from_millis(650))
            .ok()
            .flatten()
    }
    fn observe_owned_fixture_transport(&self, retire: bool) -> Option<u32> {
        let (reply, result) = mpsc::channel();
        let (state, event) = &*self.queue;
        state.lock().ok()?.fixture_observer = Some((retire, reply));
        event.notify_one();
        result
            .recv_timeout(Duration::from_millis(650))
            .ok()
            .flatten()
    }
    fn enqueue(&self, job: Job) {
        let (state, event) = &*self.queue;
        state.lock().unwrap_or_else(|e| e.into_inner()).latest = Some(job);
        event.notify_one();
    }
}
impl Worker {
    fn shutdown(&mut self) -> bool {
        let (state, event) = &*self.queue;
        let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
        state.stop = true;
        state.latest = None;
        state.memory_request = None;
        state.fixture_observer = None;
        event.notify_one();
        drop(state);
        self.task.take().is_none_or(|t| t.join().unwrap_or(false))
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}
struct Pending {
    target: Url,
    tab: model::Id,
    container: model::Id,
    preparing: Arc<AtomicBool>,
    canceled: Arc<AtomicBool>,
    draft_edited: bool,
    history: Option<model::WebHistory>,
    response: Receiver<LoadResult>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Release);
    }
}
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, PartialEq)]
struct ProjectionRefresh {
    target: Target,
    tab: model::Id,
    scroll: i32,
}

#[derive(Default)]
pub(super) struct Lab {
    #[cfg(target_os = "linux")]
    projection_refresh: Option<ProjectionRefresh>,
    #[cfg(target_os = "linux")]
    stopped_projection: Option<ProjectionRefresh>,
    pending: Option<Pending>, // A new address invalidates any queued/in-flight result.
    error_page: Option<ErrorPage>, // Ephemeral; never stored as document or history.
    error_history: Option<model::WebHistory>,
    mounted_prepared: u32,
    mounted_prepared_bitmaps: u32,
    geometry_retries: u32,
    network_epoch: u64,
    deferred: std::collections::BTreeMap<model::Id, (Partition, Url)>,
    worker: Option<Worker>,
    poll: Timer,
    owner: Weak<RefCell<App>>,
}

pub(super) fn configure(app: &Rc<RefCell<App>>, port: u16, ca: &Path) -> Result<(), String> {
    configure_dns_fixture(app, port, ca, None)
}

pub(super) fn configure_dns_fixture(
    app: &Rc<RefCell<App>>,
    port: u16,
    ca: &Path,
    dns_port: Option<u16>,
) -> Result<(), String> {
    configure_lane(app, port, ca, dns_port, Lane::Portable)
}

#[cfg(target_os = "linux")]
pub(super) fn configure_isolated(
    app: &Rc<RefCell<App>>,
    port: u16,
    ca: &Path,
) -> Result<(), String> {
    configure_lane(app, port, ca, None, Lane::Isolated)
}

fn configure_lane(
    app: &Rc<RefCell<App>>,
    port: u16,
    ca: &Path,
    dns_port: Option<u16>,
    lane: Lane,
) -> Result<(), String> {
    let origin = Origin::new(port)
        .and_then(|o| o.with_dns_fixture(dns_port))
        .map_err(|e| e.to_string())?;
    if !ca.is_absolute() || !fs::symlink_metadata(ca).is_ok_and(|m| m.is_file() && m.len() <= 65536)
    {
        return Err("Supply an absolute path to the small, regular HTTPS test CA file.".into());
    }
    let mut pem = Vec::new();
    fs::File::open(ca)
        .and_then(|f| f.take(65537).read_to_end(&mut pem))
        .map_err(|_| "Cannot read the HTTPS test CA.")?;
    if pem.is_empty() || pem.len() > super::lab_ipc::CA_CAP {
        return Err("Supply a small, regular HTTPS test CA file.".into());
    }
    #[cfg(target_os = "linux")]
    let transport = if lane == Lane::Isolated {
        TransportProcess::spawn_brokered(origin, &pem)?
    } else {
        TransportProcess::spawn(origin, &pem)?
    };
    #[cfg(not(target_os = "linux"))]
    let transport = TransportProcess::spawn(origin, &pem)?;
    let mut a = app.borrow_mut();
    if a.standalone_name.is_some() || a.lab.worker.is_some() {
        return Err("The lab requires a fresh ordinary browser window.".into());
    }
    a.lab.worker = Some(Worker::new(transport, pem.into(), lane)?);
    a.lab.owner = Rc::downgrade(app);
    a.sync_views(true);
    Ok(())
}

pub(super) fn manual(port: u16, ca: &Path) -> Result<(), String> {
    manual_lane(port, ca, Lane::Portable)
}

#[cfg(target_os = "linux")]
pub(super) fn manual_isolated(port: u16, ca: &Path) -> Result<(), String> {
    manual_lane(port, ca, Lane::Isolated)
}

fn manual_lane(port: u16, ca: &Path, lane: Lane) -> Result<(), String> {
    // No persistent authority, and never reads the ordinary user's profile.
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let profile = Profile(scratch.path().join("https-lab-profile"));
    let seed = profile.built_in()?;
    let (ui, app) = super::open_native(&seed, Some(profile), false)?;
    configure_lane(&app, port, ca, None, lane)?;
    let result = ui.run().map_err(|e| e.to_string());
    let _ = app.borrow_mut().close_https_service();
    result
}

impl App {
    #[cfg(target_os = "linux")]
    pub(super) fn refreshing_isolated_projection(&self) -> bool {
        self.lab.projection_refresh.is_some() || self.lab.stopped_projection.is_some()
    }

    /// The desktop may re-composite existing pixels, but never reflows even
    /// cached remote markup. A wheel, zoom or resize asks the no-network
    /// renderer for exactly the newest viewport, using its opaque saved packet.
    #[cfg(target_os = "linux")]
    pub(super) fn refresh_isolated_projection(&mut self, u: &crate::ShellWindow) -> bool {
        let Some(p) = self.view.as_ref().and_then(|v| v.projected()) else {
            return false;
        };
        let tab = self.browser.active();
        if self.view_owner != tab.id || self.lab.error_page.is_some() {
            return false;
        }
        let Some(target) = Target::screen(self, u) else {
            return true;
        };
        let request = ProjectionRefresh {
            target,
            tab: tab.id,
            scroll: tab.scroll,
        };
        if p.fits(target.w, target.h, target.scale, tab.scroll) {
            self.lab.stopped_projection = None;
            if self.lab.projection_refresh.is_some() {
                self.cancel_https();
                u.set_https_loading(false);
            }
            return false;
        }
        if self.lab.stopped_projection == Some(request) {
            return true;
        }
        if self.lab.pending.is_some()
            && self.lab.projection_refresh.is_none_or(|old| old == request)
        {
            return true;
        }
        let Some(address) = tab.place().web_address() else {
            return false;
        };
        let Some(article) = self.browser.cached_isolated(address) else {
            return false;
        };
        let original = article.url.clone();
        self.cancel_https();
        self.lab.stopped_projection = None;
        self.lab.projection_refresh = Some(request);
        // An older frame may remain visible during a brief resize, but it
        // must never keep active link targets at the wrong geometry or scroll.
        self.page_focus = Default::default();
        self.semantic_viewport = None;
        self.semantic_generation = self.semantic_generation.wrapping_add(1);
        u.set_page_semantics(crate::rows(vec![]));
        self.enqueue_https(original, Load::Retained(article), true, None);
        true
    }

    #[cfg(target_os = "linux")]
    fn present_isolated_refresh(
        &mut self,
        view: katakage::view::View,
        layout: Option<Layout>,
    ) -> bool {
        let Some(next) = layout else { return false };
        self.view = Some(view);
        self.scene = Some(next.scene);
        self.clean_frame = next.surface;
        self.size = (next.target.w, next.target.h);
        self.paint_scale = next.target.scale;
        self.page_focus = Default::default();
        self.semantic_viewport = None;
        self.semantic_generation = self.semantic_generation.wrapping_add(1);
        self.find.layout_changed(self.scene.as_ref());
        self.notice.clear();
        self.sync_views(false);
        self.paint(true);
        true
    }

    #[cfg(target_os = "linux")]
    pub(super) fn clear_stopped_projection(&mut self) {
        self.lab.stopped_projection = None;
    }
    #[cfg(target_os = "linux")]
    pub(super) fn isolated_renderer_peak(&self) -> Option<usize> {
        let address = self.browser.active().place().web_address()?;
        self.browser.cached_isolated(address)?.renderer_peak()
    }
    #[cfg(target_os = "linux")]
    pub(super) fn isolated_projection_abi(&self) -> Option<u32> {
        if self.lab.worker.as_ref()?.lane != Lane::Isolated {
            return None;
        }
        let url = self.browser.active().place().web_address()?;
        let article = self.browser.cached_isolated(url)?;
        article.isolated_parts().map(|(_, _, abi)| abi)
    }
    pub(super) fn cancel_https(&mut self) {
        #[cfg(target_os = "linux")]
        {
            self.lab.projection_refresh = None;
        }
        self.lab.pending = None;
        self.lab.poll.stop();
    }
    pub(super) fn close_https_service(&mut self) -> bool {
        self.cancel_https();
        self.lab.worker.take().is_some_and(|mut w| w.shutdown())
    }
    pub(super) fn observe_owned_fixture_transport(&self, retire: bool) -> Option<u32> {
        if self.https_pending() {
            return None;
        }
        self.lab
            .worker
            .as_ref()?
            .observe_owned_fixture_transport(retire)
    }
    pub(super) fn https_worker_memory(&self) -> Option<ProcessMemory> {
        self.lab.worker.as_ref()?.sample_memory()
    }
    pub(super) fn new_https_scope(&mut self) {
        self.cancel_https();
        self.clear_https_error();
        self.lab.network_epoch = self.lab.network_epoch.saturating_add(1);
        self.lab.deferred.clear();
    }
    pub(super) fn https_enabled(&self) -> bool {
        self.standalone_name.is_none() && self.lab.worker.is_some()
    }
    pub(super) fn https_pending(&self) -> bool {
        self.lab.pending.is_some()
    }
    pub(super) fn visible_verified_https_address(&self) -> Option<&str> {
        let tab = self.browser.active();
        (self.https_enabled()
            && self.view_owner == tab.id
            && self.view.as_ref().is_some_and(|v| v.local_root().is_none())
            && self.lab.error_page.is_none())
        .then(|| tab.place().web_address())
        .flatten()
    }
    pub(super) fn note_web_draft_edit(&mut self, source: i32) {
        if source == 1 {
            if self.panel == "https-info" {
                self.panel.clear();
                self.sync_menu();
            }
            if let Some(active) = self.lab.pending.as_mut() {
                active.draft_edited = true;
            }
        }
    }
    pub(super) fn stop_https_loading(&mut self) -> bool {
        let Some(p) = self.lab.pending.as_ref() else {
            return false;
        };
        let keep_draft = p.draft_edited;
        #[cfg(target_os = "linux")]
        if let Some(request) = self.lab.projection_refresh {
            self.lab.stopped_projection = Some(request);
        }
        self.cancel_https();
        self.notice.clear();
        self.sync_views(!keep_draft);
        if keep_draft {
            if let Some(u) = self.ui.upgrade() {
                u.invoke_resume_address();
            }
        } else {
            self.restore_content_focus();
        }
        true
    }
    pub(super) fn https_is_preparing(&self) -> bool {
        self.lab
            .pending
            .as_ref()
            .is_some_and(|p| p.preparing.load(Ordering::Acquire))
    }
    /// Real address-field entry calls this before the legacy local/offline handler.
    pub(super) fn try_https_address(&mut self, raw: &str) -> bool {
        let Some(worker) = self.lab.worker.as_ref() else {
            return false;
        };
        if self.standalone_name.is_some() {
            return false;
        }
        let raw = raw.trim();
        let Some((scheme, _)) = raw.split_once(':') else {
            return false;
        };
        if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
            return false;
        }
        let target = worker.origin.navigation(raw);
        self.start_https(target);
        true
    }
    /// A link in a web document has only the authority to resolve against the
    /// verified origin of the document. There is deliberately no local fallback.
    fn approved_article_link(&self, current: &str, reference: &str) -> Result<Url, Error> {
        let origin = self.lab.worker.as_ref().ok_or(Error::DeniedOrigin)?.origin;
        let url = origin.typed(current)?;
        // Fragment-only destinations stay in the response resource; author
        // bases are applied only to independent addresses.
        let base = if reference.trim_matches(' ').starts_with('#') {
            url
        } else {
            self.browser
                .web_link_base(current)
                .and_then(|base| origin.typed(base).ok())
                .unwrap_or(url)
        };
        origin.follow(&base, reference)
    }
    pub(super) fn defer_https_link(&mut self, reference: &str) -> Option<bool> {
        let active = self.browser.active();
        let current = active.place().web_address()?;
        let (from, scope) = (active.id, active.container);
        // No network starts from a background click. The destination is
        // kept out of Tab serialization and re-approved on activation.
        let target = match self.approved_article_link(current, reference) {
            Ok(url) => url,
            Err(e) => {
                self.notice = e.to_string();
                self.sync_views(false);
                return Some(false);
            }
        };
        let id = match self.browser.new_tab(scope) {
            Ok(id) => id,
            Err(e) => {
                self.notice = e;
                self.sync_views(false);
                return Some(false);
            }
        };
        if let Err(e) = self.browser.select(from) {
            self.notice = e;
            self.sync_views(false);
            return Some(false);
        }
        let partition = Partition {
            epoch: self.lab.network_epoch,
            container: scope,
        };
        self.lab.deferred.insert(id, (partition, target));
        self.notice.clear();
        // Existing local tabs may be saved by subsequent ordinary actions.
        // Neither the deferred address nor the queued label enters that data.
        self.sync_views(false);
        Some(true)
    }
    pub(super) fn has_deferred_https(&self, id: model::Id) -> bool {
        self.lab.deferred.contains_key(&id)
    }
    pub(super) fn discard_deferred_https(&mut self, id: model::Id) {
        self.lab.deferred.remove(&id);
    }
    pub(super) fn activate_deferred_https(&mut self) -> bool {
        let tab = self.browser.active();
        let Some((scope, target)) = self.lab.deferred.remove(&tab.id) else {
            return false;
        };
        let Some(worker) = self.lab.worker.as_ref() else {
            return false;
        };
        if tab.place() != &model::Place::New
            || scope.epoch != self.lab.network_epoch
            || scope.container != tab.container
        {
            return false;
        }
        let Ok(approved) = worker.origin.typed(target.as_str()) else {
            return false;
        };
        self.reset_view(None);
        self.start_https(Ok(approved));
        true
    }
    pub(super) fn follow_https(&mut self, reference: &str) -> bool {
        let Some(current) = self.browser.active().place().web_address() else {
            return false;
        };
        let result = self.approved_article_link(current, reference);
        if let Ok(target) = &result {
            if model::web_document_key(current) == model::web_document_key(target.as_str())
                && self.browser.has_web_document(target.as_str())
            {
                #[cfg(target_os = "linux")]
                if self
                    .lab
                    .worker
                    .as_ref()
                    .is_some_and(|w| w.lane == Lane::Isolated)
                {
                    self.start_https(Ok(target.clone()));
                    return true;
                }
                let done = self
                    .browser
                    .open_place(model::Place::Web(target.as_str().to_owned()));
                self.commit_https_view(done, 0, None, false);
                return true;
            }
        }
        self.start_https(result);
        true
    }
    pub(super) fn reload_https(&mut self) -> bool {
        if self.lab.error_page.is_some() {
            self.https_error_command("retry");
            return true;
        }
        let Some(current) = self.browser.active().place().web_address() else {
            return false;
        };
        let result = self
            .lab
            .worker
            .as_ref()
            .ok_or(Error::DeniedOrigin)
            .and_then(|worker| worker.origin.typed(current));
        self.start_https(result);
        true
    }
    pub(super) fn restore_uncached_https_tab(&mut self) -> bool {
        let history = self.browser.uncached_active_web();
        self.restore_https_entry(history)
    }
    pub(super) fn restore_https_history(&mut self, delta: i32) -> bool {
        let history = self.browser.web_history(delta);
        if let (Some(step), Some(worker)) = (&history, &self.lab.worker) {
            if self.browser.has_web_document(&step.address) {
                let Ok(target) = worker.origin.typed(&step.address) else {
                    return false;
                };
                #[cfg(target_os = "linux")]
                if worker.lane == Lane::Isolated {
                    if let Some(retained) = self.browser.cached_isolated(target.as_str()) {
                        self.cancel_https();
                        self.clear_stopped_projection();
                        self.clear_https_error();
                        self.enqueue_https(target, Load::Retained(retained), false, history);
                        return true;
                    }
                }
                let Some(retained) = self.browser.retained_article_for_background(&target) else {
                    return false; // Small or same-document history stays immediate.
                };
                self.cancel_https();
                self.clear_https_error();
                self.enqueue_https(target, Load::Retained(retained), false, history);
                return true;
            }
        }
        self.restore_https_entry(history)
    }
    fn restore_https_entry(&mut self, plan: Option<model::WebHistory>) -> bool {
        let Some(history) = plan else {
            return false;
        };
        let Some(worker) = &self.lab.worker else {
            return false;
        };
        let target = worker.origin.typed(&history.address);
        self.start_https_in_history(target, Some(history));
        true
    }
    fn start_https(&mut self, target: Result<Url, Error>) {
        self.start_https_in_history(target, None);
    }
    fn start_https_in_history(
        &mut self,
        target: Result<Url, Error>,
        history: Option<model::WebHistory>,
    ) {
        self.cancel_https();
        #[cfg(target_os = "linux")]
        self.clear_stopped_projection();
        self.clear_https_error();
        let target = match target {
            Ok(v) => v,
            Err(e) => {
                self.https_notice(e.to_string());
                return;
            }
        };
        #[cfg(target_os = "linux")]
        if self
            .lab
            .worker
            .as_ref()
            .is_some_and(|w| w.lane == Lane::Isolated)
            && self
                .browser
                .active()
                .place()
                .web_address()
                .is_some_and(|current| {
                    current != target.as_str()
                        && model::web_document_key(current)
                            == model::web_document_key(target.as_str())
                })
        {
            if let Some(retained) = self.browser.cached_isolated(target.as_str()) {
                self.enqueue_https(target, Load::Retained(retained), false, history);
                return;
            }
        }
        self.enqueue_https(target.clone(), Load::Network(target), false, history);
    }
    fn enqueue_https(
        &mut self,
        original: Url,
        load: Load,
        draft_edited: bool,
        history: Option<model::WebHistory>,
    ) {
        let Some(worker) = self.lab.worker.as_ref() else {
            return;
        };
        let (reply, response) = mpsc::channel();
        let canceled = Arc::new(AtomicBool::new(false));
        let preparing = Arc::new(AtomicBool::new(false));
        let tab = self.browser.active();
        let viewport = self.ui.upgrade().and_then(|u| Target::screen(self, &u));
        let current = if let Some(step) = &history {
            step.scroll.map(|y| (step.address.clone(), y))
        } else {
            tab.place()
                .web_address()
                .map(|addr| (addr.to_owned(), tab.stored_scroll().unwrap_or(tab.scroll)))
        };
        self.lab.pending = Some(Pending {
            target: original,
            tab: tab.id,
            container: tab.container,
            preparing: preparing.clone(),
            canceled: canceled.clone(),
            draft_edited,
            history,
            response,
        });
        worker.enqueue(Job {
            load,
            partition: Partition {
                epoch: self.lab.network_epoch,
                container: tab.container,
            },
            viewport,
            current,
            preparing,
            canceled,
            reply,
        });
        let owner = self.lab.owner.clone();
        self.lab.poll.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(32),
            move || {
                if let Some(app) = owner.upgrade() {
                    if let Ok(mut a) = app.try_borrow_mut() {
                        a.poll_https();
                    }
                }
            },
        );
        #[cfg(target_os = "linux")]
        let status = if self.lab.projection_refresh.is_some() {
            "Rendering test page"
        } else {
            "Loading test article"
        };
        #[cfg(not(target_os = "linux"))]
        let status = "Loading test article";
        self.notice = status.into();
        self.sync_views(!draft_edited);
    }
    pub(super) fn poll_https(&mut self) {
        let (original, draft_edited, history, result) = match self.lab.pending.as_ref() {
            None => return,
            Some(p)
                if p.tab != self.browser.active().id
                    || p.container != self.browser.active().container =>
            {
                self.cancel_https();
                return;
            }
            Some(p) => match p.response.try_recv() {
                Ok(v) => (p.target.clone(), p.draft_edited, p.history.clone(), v),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => (
                    p.target.clone(),
                    p.draft_edited,
                    p.history.clone(),
                    Err(Failure {
                        reason: Error::WorkerUnavailable,
                        at: p.target.clone(),
                    }),
                ),
            },
        };
        #[cfg(target_os = "linux")]
        let refresh = self.lab.projection_refresh;
        self.cancel_https();
        match result {
            Ok(Arrival {
                article,
                view,
                mut layout,
            }) => {
                let actual = self.ui.upgrade().and_then(|u| Target::screen(self, &u));
                if layout.as_ref().map(|l| l.target) != actual {
                    if actual.is_some() {
                        // This consumes the old layout, not the verified document.
                        // No extra network and no fallback layout on the UI thread.
                        self.lab.geometry_retries = self.lab.geometry_retries.saturating_add(1);
                        #[cfg(target_os = "linux")]
                        if let (Some(mut want), Some(now)) = (refresh, actual) {
                            want.target = now;
                            self.lab.projection_refresh = Some(want);
                        }
                        self.enqueue_https(
                            original,
                            Load::Reflow(article, view),
                            draft_edited,
                            history,
                        );
                        return;
                    }
                    layout = None;
                }
                let skipped = article.missing_assets;
                let projected_scroll = view.projected().map(|p| p.offset());
                let prepared = self
                    .browser
                    .open_web_with_view(article, view, history.as_ref());
                if prepared.is_ok() {
                    if let Some(offset) = projected_scroll {
                        self.browser.active_mut().set_scroll(offset);
                    }
                }
                #[cfg(target_os = "linux")]
                if refresh.is_some() {
                    match prepared {
                        Ok(view) => {
                            self.present_isolated_refresh(view, layout);
                        }
                        Err(e) => {
                            self.notice = e;
                            self.sync_views(false);
                        }
                    }
                    return;
                }
                self.commit_https_view(prepared.map(Some), skipped, layout, draft_edited);
            }
            Err(ref f) if f.reason == Error::Superseded => {}
            Err(Failure { reason, at }) => {
                if let Some(page) = ErrorPage::from_failure(reason, at, original) {
                    self.show_https_error_with_history(page, draft_edited, history);
                } else {
                    self.notice = reason.to_string();
                    self.sync_views(!draft_edited);
                }
            }
        }
    }
    #[cfg(test)]
    pub(super) fn show_https_error(&mut self, page: ErrorPage, draft_edited: bool) {
        self.show_https_error_with_history(page, draft_edited, None);
    }
    fn show_https_error_with_history(
        &mut self,
        page: ErrorPage,
        draft_edited: bool,
        history: Option<model::WebHistory>,
    ) {
        self.lab.error_history = history;
        self.lab.error_page = Some(page);
        self.panel.clear();
        self.find = Default::default();
        self.notice.clear();
        self.sync_views(!draft_edited);
        if !draft_edited {
            self.restore_content_focus();
        }
    }
    pub(super) fn clear_https_error(&mut self) {
        self.lab.error_page = None;
        self.lab.error_history = None;
    }
    pub(super) fn https_error_address(&self) -> Option<&str> {
        self.lab.error_page.as_ref().map(ErrorPage::address)
    }
    pub(super) fn sync_https_error(&self, u: &super::ShellWindow) {
        let Some(page) = &self.lab.error_page else {
            u.set_error_visible(false);
            return;
        };
        let (state, title, explanation, details) = page.copy();
        u.set_error_state(state.into());
        u.set_error_title(title.into());
        u.set_error_explanation(explanation.into());
        u.set_error_details(details.into());
        u.set_error_expanded(page.expanded);
        u.set_error_address(page.address().into());
        u.set_error_untrusted(page.unsafe_connection());
        u.set_error_can_retry(page.retry().is_some());
        u.set_error_visible(true);
    }
    pub(super) fn leave_https_error(&mut self, back: bool) -> bool {
        self.cancel_https();
        if self.lab.error_page.is_none() {
            return false;
        }
        if back {
            self.clear_https_error();
            if self.view.is_none() && self.browser.active().place().web_address().is_some() {
                if self.browser.active().can_back() {
                    return false; // Back should leave the unmounted history entry.
                }
                if let Ok(v) = self.browser.open_place(model::Place::New) {
                    self.reset_view(v);
                    self.save();
                }
            }
            self.sync_views(true);
            self.restore_content_focus();
        }
        true
    }
    pub(super) fn https_error_command(&mut self, command: &str) {
        let Some(page) = self.lab.error_page.as_mut() else {
            return;
        };
        match command {
            "details" => {
                page.expanded = !page.expanded;
                if let Some(u) = self.ui.upgrade() {
                    u.set_error_expanded(page.expanded);
                }
            }
            "back" => {
                self.handle("back");
            }
            "retry" => {
                if let Some(address) = page.retry() {
                    let result = self
                        .lab
                        .worker
                        .as_ref()
                        .ok_or(Error::DeniedOrigin)
                        .and_then(|worker| worker.origin.navigation(address.as_str()));
                    let history = self.lab.error_history.clone();
                    self.start_https_in_history(result, history);
                }
            }
            _ => {}
        }
    }
    fn commit_https_view(
        &mut self,
        view: Result<Option<katakage::view::View>, String>,
        skipped: usize,
        layout: Option<Layout>,
        draft_edited: bool,
    ) {
        match view {
            Ok(v) => {
                self.reset_view(v);
                let mut prepared = false;
                if let Some(done) = layout {
                    if self.ui.upgrade().and_then(|u| Target::screen(self, &u)) == Some(done.target)
                    {
                        self.scene = Some(done.scene);
                        if done.surface.is_some() {
                            self.lab.mounted_prepared_bitmaps =
                                self.lab.mounted_prepared_bitmaps.saturating_add(1);
                        }
                        self.clean_frame = done.surface;
                        self.size = (done.target.w, done.target.h);
                        self.paint_scale = done.target.scale;
                        self.semantic_generation = self.semantic_generation.wrapping_add(1);
                        self.semantic_viewport = None;
                        self.lab.mounted_prepared = self.lab.mounted_prepared.saturating_add(1);
                        prepared = true;
                    }
                }
                if skipped > 0 {
                    self.notice =
                        "Some test resources were skipped by the origin, format or size limits."
                            .into();
                }
                self.save();
                self.sync_views(!draft_edited);
                // With matching geometry, sync_views leaves the prepared
                // scene intact. Publish it explicitly only if the new
                // document has not already presented its pixels.
                if prepared
                    && self
                        .ui
                        .upgrade()
                        .is_some_and(|u| !u.get_page_surface_ready())
                {
                    self.paint(true);
                }
                if !draft_edited {
                    self.restore_content_focus();
                }
            }
            Err(msg) => self.https_notice(msg),
        }
    }
    pub(super) fn https_bitmap_count(&self) -> u32 {
        self.lab.mounted_prepared_bitmaps
    }
    pub(super) fn https_layout_counts(&self) -> (u32, u32) {
        (self.lab.mounted_prepared, self.lab.geometry_retries)
    }
    fn https_notice(&mut self, s: String) {
        self.notice = s;
        // Don't display the attempted address over a different, already
        // painted document, including during TLS and after a failed request.
        self.sync_views(true);
    }
}
