//! Coordinates the optional lab without performing network I/O on the UI thread.
use super::{
    lab_error::ErrorPage,
    lab_process::{ProcessMemory, TransportProcess},
    lab_transport::{Article, Error, Failure, Origin},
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

type LoadResult = Result<Article, Failure>;
struct Job {
    target: Url,
    canceled: Arc<AtomicBool>,
    reply: Sender<LoadResult>,
}
#[derive(Default)]
struct Queue {
    latest: Option<Job>,
    memory_request: Option<Sender<Option<ProcessMemory>>>,
    stop: bool,
}
type Shared = Arc<(Mutex<Queue>, Condvar)>;
struct Worker {
    queue: Shared,
    origin: Origin,
    task: Option<thread::JoinHandle<bool>>,
}
impl Worker {
    fn new(mut transport: TransportProcess) -> Result<Self, String> {
        let origin = transport.origin();
        let queue: Shared = Default::default();
        let shared = queue.clone();
        let task = thread::Builder::new()
            .name("katakage-https-fixture".into())
            .spawn(move || loop {
                let (state, event) = &*shared;
                let guard = state.lock().unwrap_or_else(|e| e.into_inner());
                let mut guard = event
                    .wait_while(guard, |q| {
                        q.latest.is_none() && q.memory_request.is_none() && !q.stop
                    })
                    .unwrap_or_else(|e| e.into_inner());
                if guard.stop {
                    drop(guard);
                    return transport.stop();
                }
                if let Some(observer) = guard.memory_request.take() {
                    drop(guard);
                    let _ = observer.send(transport.sample_memory());
                    continue;
                }
                let Some(job) = guard.latest.take() else {
                    continue;
                };
                drop(guard);
                if !job.canceled.load(Ordering::Acquire) {
                    let Job {
                        target,
                        canceled,
                        reply,
                    } = job;
                    let result = transport.load(target, &canceled);
                    let _ = reply.send(result);
                }
            })
            .map_err(|_| "Cannot start the HTTPS lab worker.")?;
        Ok(Self {
            queue,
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
    canceled: Arc<AtomicBool>,
    response: Receiver<LoadResult>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Release);
    }
}
#[derive(Default)]
pub(super) struct Lab {
    pending: Option<Pending>, // A new address invalidates any queued/in-flight result.
    error_page: Option<ErrorPage>, // Ephemeral; never stored as document or history.
    worker: Option<Worker>,
    poll: Timer,
    owner: Weak<RefCell<App>>,
}

pub(super) fn configure(app: &Rc<RefCell<App>>, port: u16, ca: &Path) -> Result<(), String> {
    let origin = Origin::new(port).map_err(|e| e.to_string())?;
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
    let transport = TransportProcess::spawn(origin, &pem)?;
    let mut a = app.borrow_mut();
    if a.standalone_name.is_some() || a.lab.worker.is_some() {
        return Err("The lab requires a fresh ordinary browser window.".into());
    }
    a.lab.worker = Some(Worker::new(transport)?);
    a.lab.owner = Rc::downgrade(app);
    a.sync_views(true);
    Ok(())
}

pub(super) fn manual(port: u16, ca: &Path) -> Result<(), String> {
    // No persistent authority, and never reads the ordinary user's profile.
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let profile = Profile(scratch.path().join("https-lab-profile"));
    let seed = profile.built_in()?;
    let (ui, app) = super::open_native(&seed, Some(profile), false)?;
    configure(&app, port, ca)?;
    let result = ui.run().map_err(|e| e.to_string());
    let _ = app.borrow_mut().close_https_service();
    result
}

impl App {
    pub(super) fn cancel_https(&mut self) {
        self.lab.pending = None;
        self.lab.poll.stop();
    }
    pub(super) fn close_https_service(&mut self) -> bool {
        self.cancel_https();
        self.lab.worker.take().is_some_and(|mut w| w.shutdown())
    }
    pub(super) fn https_worker_memory(&self) -> Option<ProcessMemory> {
        self.lab.worker.as_ref()?.sample_memory()
    }
    pub(super) fn https_enabled(&self) -> bool {
        self.standalone_name.is_none() && self.lab.worker.is_some()
    }
    pub(super) fn https_pending(&self) -> bool {
        self.lab.pending.is_some()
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
        let target = worker.origin.typed(raw);
        self.start_https(target);
        true
    }
    /// A link in a web document has only the authority to resolve against the
    /// verified origin of the document. There is deliberately no local fallback.
    pub(super) fn follow_https(&mut self, reference: &str) -> bool {
        let Some(current) = self.browser.active().place().web_address() else {
            return false;
        };
        let Some(worker) = self.lab.worker.as_ref() else {
            self.https_notice(Error::DeniedOrigin.to_string());
            return true;
        };
        let origin = worker.origin;
        let result = origin
            .typed(current)
            .and_then(|base| origin.follow(&base, reference));
        if let Ok(target) = &result {
            if model::web_document_key(current) == model::web_document_key(target.as_str())
                && self.browser.has_web_document(target.as_str())
            {
                let done = self
                    .browser
                    .open_place(model::Place::Web(target.as_str().to_owned()));
                self.commit_https_view(done, 0);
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
    fn start_https(&mut self, target: Result<Url, Error>) {
        self.cancel_https();
        self.clear_https_error();
        let target = match target {
            Ok(v) => v,
            Err(e) => {
                self.https_notice(e.to_string());
                return;
            }
        };
        let Some(worker) = self.lab.worker.as_ref() else {
            return;
        };
        let (reply, response) = mpsc::channel();
        let canceled = Arc::new(AtomicBool::new(false));
        let tab = self.browser.active();
        self.lab.pending = Some(Pending {
            target: target.clone(),
            tab: tab.id,
            container: tab.container,
            canceled: canceled.clone(),
            response,
        });
        worker.enqueue(Job {
            target,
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
        self.https_notice("Loading test article…".into());
    }
    pub(super) fn poll_https(&mut self) {
        let (original, result) = match self.lab.pending.as_ref() {
            None => return,
            Some(p)
                if p.tab != self.browser.active().id
                    || p.container != self.browser.active().container =>
            {
                self.cancel_https();
                return;
            }
            Some(p) => match p.response.try_recv() {
                Ok(v) => (p.target.clone(), v),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => (
                    p.target.clone(),
                    Err(Failure {
                        reason: Error::WorkerUnavailable,
                        at: p.target.clone(),
                    }),
                ),
            },
        };
        self.cancel_https();
        match result {
            Ok(article) => {
                let skipped = article.missing_assets;
                let prepared = self.browser.open_web(article);
                self.commit_https_view(prepared, skipped);
            }
            Err(ref f) if f.reason == Error::Superseded => {}
            Err(Failure { reason, at }) => {
                if let Some(page) = ErrorPage::from_failure(reason, at, original) {
                    self.show_https_error(page);
                } else {
                    self.https_notice(reason.to_string());
                }
            }
        }
    }
    pub(super) fn show_https_error(&mut self, page: ErrorPage) {
        self.lab.error_page = Some(page);
        self.panel.clear();
        self.find = Default::default();
        self.notice.clear();
        self.sync_views(true);
        self.restore_content_focus();
    }
    pub(super) fn clear_https_error(&mut self) {
        self.lab.error_page = None;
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
                self.leave_https_error(true);
            }
            "retry" => {
                if let Some(address) = page.retry() {
                    let result = self
                        .lab
                        .worker
                        .as_ref()
                        .ok_or(Error::DeniedOrigin)
                        .and_then(|worker| worker.origin.typed(address.as_str()));
                    self.start_https(result);
                }
            }
            _ => {}
        }
    }
    fn commit_https_view(
        &mut self,
        view: Result<Option<katakage::view::View>, String>,
        skipped: usize,
    ) {
        match view {
            Ok(v) => {
                self.reset_view(v);
                if skipped > 0 {
                    self.notice =
                        "Some test resources were skipped by the origin, format or size limits."
                            .into();
                }
                self.save();
                self.sync_views(true);
                self.restore_content_focus();
            }
            Err(msg) => self.https_notice(msg),
        }
    }
    fn https_notice(&mut self, s: String) {
        self.notice = s;
        // Don't display the attempted address over a different, already
        // painted document, including during TLS and after a failed request.
        self.sync_views(true);
    }
}
