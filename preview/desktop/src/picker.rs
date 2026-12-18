//! App-owned chooser for local HTML only. A path from the OS dialog is input, never authority
//! to widen a document scope. Navigation still goes through the normal scoped page loader.
use super::*;
type ResultCallback = Box<dyn FnOnce(Option<PathBuf>)>;
pub(crate) trait DocumentPicker {
    fn pick(&self, u: &ShellWindow, dir: &Path, done: ResultCallback) -> Result<(), String>;
}
pub(crate) struct SystemPicker;
impl DocumentPicker for SystemPicker {
    fn pick(&self, u: &ShellWindow, dir: &Path, done: ResultCallback) -> Result<(), String> {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title("Open HTML in this workspace")
            .set_directory(dir)
            .add_filter("HTML documents", &["html", "htm"])
            .set_parent(&u.window().window_handle());
        let owner = u.clone_strong();
        slint::spawn_local(async move {
            let file = dialog.pick_file().await;
            done(file.map(|f| f.path().to_owned()));
            drop(owner);
        })
        .map(|_| ())
        .map_err(|_| "This desktop could not open a file chooser.".into())
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Ticket {
    tab: model::Id,
    workspace: model::Id,
    container: model::Id,
    address: Place,
    root: PathBuf,
}
impl Ticket {
    fn new(a: &App) -> Self {
        let t = a.browser.active();
        Self {
            tab: t.id,
            workspace: t.workspace,
            container: t.container,
            address: t.place().clone(),
            root: a.browser.document_root().to_owned(),
        }
    }
}
pub(crate) fn launch(app: &Rc<RefCell<App>>, picker: &dyn DocumentPicker) {
    let (u, ticket, dir) = {
        let mut a = app.borrow_mut();
        if a.pending_document.is_some() {
            return;
        }
        let Some(u) = a.ui.upgrade() else { return };
        let ticket = Ticket::new(&a);
        let dir = a
            .view
            .as_ref()
            .and_then(|v| v.page.path.parent())
            .unwrap_or(a.browser.document_root())
            .to_owned();
        a.pending_document = Some(ticket.clone());
        a.panel.clear();
        a.sync_menu();
        a.reset_completions();
        (u, ticket, dir)
    };
    let weak = Rc::downgrade(app);
    let status = picker.pick(
        &u,
        &dir,
        Box::new(move |chosen| {
            let Some(app) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            if a.pending_document.take() != Some(ticket.clone()) {
                return;
            }
            let Some(path) = chosen else { return }; // cancellation is a no-op, even with text in the address bar
            let result = if Ticket::new(&a) != ticket {
                Err("The active tab changed. Choose the file again in the intended tab.".into())
            } else {
                a.browser.open_chosen(&path)
            };
            match result {
                Ok(view) => {
                    a.reset_view(view);
                    a.save();
                    a.sync_views(true);
                    a.restore_content_focus();
                }
                Err(message) => {
                    a.notice = message;
                    a.sync_views(false);
                }
            }
        }),
    );
    if let Err(message) = status {
        let mut a = app.borrow_mut();
        a.pending_document = None;
        a.notice = message;
        a.sync_views(false);
    }
}
