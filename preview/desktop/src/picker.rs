//! App-owned chooser for local HTML only. A path from the OS dialog is input, never authority
//! to widen a document scope. Navigation still goes through the normal scoped page loader.
use super::*;
type ResultCallback = Box<dyn FnOnce(Option<PathBuf>)>;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Document,
    Folder,
}
pub(crate) trait DocumentPicker {
    fn pick(
        &self,
        u: &ShellWindow,
        dir: &Path,
        kind: Kind,
        done: ResultCallback,
    ) -> Result<(), String>;
}
pub(crate) struct SystemPicker;
impl DocumentPicker for SystemPicker {
    fn pick(
        &self,
        u: &ShellWindow,
        dir: &Path,
        kind: Kind,
        done: ResultCallback,
    ) -> Result<(), String> {
        let dialog = rfd::AsyncFileDialog::new()
            .set_directory(dir)
            .set_parent(&u.window().window_handle());
        let owner = u.clone_strong();
        slint::spawn_local(async move {
            let item = match kind {
                Kind::Document => {
                    dialog
                        .set_title("Open HTML in this workspace")
                        .add_filter("HTML documents", &["html", "htm"])
                        .pick_file()
                        .await
                }
                Kind::Folder => {
                    dialog
                        .set_title("Choose a local project folder")
                        .pick_folder()
                        .await
                }
            };
            done(item.map(|f| f.path().to_owned()));
            drop(owner);
        })
        .map(|_| ())
        .map_err(|_| "This desktop could not open the chooser.".into())
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Ticket {
    serial: u64,
    kind: Kind,
    tab: model::Id,
    workspace: model::Id,
    container: model::Id,
    address: Place,
    root: PathBuf,
}
impl Ticket {
    fn new(a: &App, kind: Kind) -> Self {
        let t = a.browser.active();
        Self {
            serial: a.picker_serial,
            kind,
            tab: t.id,
            workspace: t.workspace,
            container: t.container,
            address: t.place().clone(),
            root: a.browser.document_root().to_owned(),
        }
    }
}
pub(crate) fn launch(app: &Rc<RefCell<App>>, picker: &dyn DocumentPicker, kind: Kind) {
    let (u, ticket, dir, from_menu) = {
        let mut a = app.borrow_mut();
        if a.pending_document.is_some() {
            return;
        }
        let Some(u) = a.ui.upgrade() else { return };
        a.picker_serial = a.picker_serial.wrapping_add(1);
        let ticket = Ticket::new(&a, kind);
        let dir = a
            .view
            .as_ref()
            .and_then(|v| v.local_path().and_then(Path::parent))
            .unwrap_or(a.browser.document_root())
            .to_owned();
        a.pending_document = Some(ticket.clone());
        let from_menu = !a.panel.is_empty();
        a.panel.clear();
        a.sync_menu();
        a.reset_completions();
        (u, ticket, dir, from_menu)
    };
    let weak = Rc::downgrade(app);
    let status = picker.pick(
        &u,
        &dir,
        kind,
        Box::new(move |chosen| {
            let Some(app) = weak.upgrade() else { return };
            let mut a = app.borrow_mut();
            if a.pending_document.as_ref() != Some(&ticket) {
                return;
            }
            a.pending_document = None;
            // Removing the menu also removes its focused child. Restore the active
            // page/address after dismissal so the next shortcut has a real target.
            // A keyboard-opened dialog must not replace partially typed address text.
            if from_menu && Ticket::new(&a, kind) == ticket {
                a.restore_content_focus();
            }
            let Some(path) = chosen else { return };
            if Ticket::new(&a, kind) == ticket && kind == Kind::Folder {
                if let Err(message) = a.choose_root(&path) {
                    a.notice = message;
                    a.sync_views(false);
                }
                return;
            }
            let result = if Ticket::new(&a, kind) != ticket {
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
        // A failed platform launch never calls the dismiss callback. The menu
        // item is already gone, so return focus exactly as for a menu cancel.
        if from_menu {
            a.restore_content_focus();
        }
    }
}
