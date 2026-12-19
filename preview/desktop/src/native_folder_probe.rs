//! An ordinary UI path exercised against a real, parented system folder dialog.
//! All documents, picker inputs and receipts here belong to the temporary probe.
use super::*;
use slint::{platform::Key, LogicalSize, Model, TimerMode};
use std::{cell::Cell, fs, time::Instant};

pub(super) const LEAF: &str = "Katakage chosen workspace";
pub(super) fn blank_scope(ui: &ShellWindow, app: &App, selected: &Path) -> bool {
    app.browser.document_root() == selected
        && app.browser.tabs.len() == 1
        && app.browser.active().place() == &Place::New
        && app.browser.bookmarks.is_empty()
        && app.view.is_none()
        && app.scene.is_none()
        && app.document_states.is_empty()
        && ui.get_is_new()
        && ui.get_address_focused()
        && ui.get_page_semantics().row_count() == 0
}
pub(super) fn new_document(
    ui: &ShellWindow,
    a: &App,
    exact: &Path,
    title: &str,
    present: &str,
    absent: &str,
) -> bool {
    let url = "katakage://local/notes.html";
    a.view
        .as_ref()
        .is_some_and(|v| v.local_path() == Some(exact))
        && a.browser.active().title == title
        && a.browser.active().address() == url
        && ui.get_window_title().as_str() == format!("{title} | Katakage")
        && ui.get_address() == url
        && a.scene
            .as_ref()
            .is_some_and(|s| !s.find(present, 2).is_empty() && s.find(absent, 2).is_empty())
}
pub(super) fn run(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if fs::read_dir(out)
        .map_err(|e| e.to_string())?
        .next()
        .is_some()
    {
        return Err("Use an empty folder-receipt directory.".into());
    }
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let initial = tmp.path().join("start");
    let selected = initial.join(LEAF);
    fs::create_dir_all(selected.join("Katakage directory sentinel")).map_err(|e| e.to_string())?;
    let seed = initial.join("notes.html");
    let exact = selected.join("notes.html");
    fs::write(
        &seed,
        "<title>The original folder</title><p>Amber binder</p>",
    )
    .and_then(|_| {
        fs::write(
            &exact,
            "<title>The selected folder</title><p>Violet binder</p>",
        )
    })
    .map_err(|e| e.to_string())?;
    let selected = selected.canonicalize().map_err(|e| e.to_string())?;
    let exact = exact.canonicalize().map_err(|e| e.to_string())?;
    let (u, app) = open_native(
        &seed,
        Some(Profile(tmp.path().join("disposable-profile"))),
        true,
    )?;
    let out = out.to_owned();
    u.window().set_size(LogicalSize::new(900., 620.));
    let owner = u.as_weak();
    let began = Instant::now();
    let step = Cell::new(0u8);
    let returned_at = Cell::new(None::<Instant>);
    let result = Rc::new(RefCell::new(None::<Result<(), String>>));
    let status = result.clone();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated,Duration::from_millis(150),move||{
        if status.borrow().is_some(){return;}
        let tick=(||->Result<bool,String>{
            let u=owner.upgrade().ok_or("Owned folder window closed.")?;
            if began.elapsed()>Duration::from_secs(60){return Err(format!("Native directory test timed out at stage {}.",step.get()));}
            match step.get(){
                0=>{
                    if !u.window().is_visible() || !native_probe::near_size(&u,900.,620.) {return Ok(false);}
                    if u.get_window_title()!="The original folder | Katakage" {return Err("Wrong original document.".into());}
                    u.invoke_action("bookmark".into());if app.borrow().browser.bookmarks.len()!=1{return Err("Original bookmark was not saved.".into());}
                    // Confirm the user-facing menu item exists before invoking the same live callback.
                    u.invoke_action("menu".into());let model=u.get_menu_items();
                    if !(0..model.row_count()).filter_map(|i|model.row_data(i)).any(|r|r.action=="choose-folder"){return Err("Open local folder missing from menu.".into());}
                    u.invoke_action("choose-folder".into());
                    if app.borrow().pending_document.is_none(){return Err("Folder chooser was not requested.".into());}
                    let p=out.join("folder-request.writing");fs::write(&p,serde_json::to_vec(&serde_json::json!({"pid":std::process::id(),"fixture":LEAF,"title":"Choose a local project folder"})).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;fs::rename(p,out.join("folder-request.json")).map_err(|e|e.to_string())?;
                },
                1=>{
                    if app.borrow().pending_document.is_some(){return Ok(false);}
                    let a = app.borrow();
                    if !blank_scope(&u,&a,&selected){
                        let elapsed = returned_at.get().unwrap_or_else(|| {
                            let now = Instant::now();
                            returned_at.set(Some(now));
                            now
                        }).elapsed();
                        // Native ownership/focus can return on a later Winit turn.
                        if elapsed < Duration::from_secs(3) { return Ok(false); }
                        let v=serde_json::json!({
                            "exact_root":a.browser.document_root()==selected,
                            "one_new_tab":a.browser.tabs.len()==1 && a.browser.active().place()==&Place::New,
                            "no_old_bookmark":a.browser.bookmarks.is_empty(),
                            "no_old_scene":a.view.is_none() && a.scene.is_none() && a.document_states.is_empty(),
                            "shows_new_tab":u.get_is_new(),
                            "address_focused":u.get_address_focused(),
                            "empty_semantics":u.get_page_semantics().row_count()==0,
                            "notice_visible":!a.notice.is_empty()
                        });
                        fs::write(out.join("folder-app-observation.json"),serde_json::to_vec_pretty(&v).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                        return Err("Real folder selection did not produce the exact clean scope and focused address.".into());
                    }
                    drop(a);
                    for c in "notes.html".chars(){smoke::key(&u,c.to_string().into());}smoke::key(&u,Key::Return.into());
                },
                _=>{
                    if !new_document(&u,&app.borrow(),&exact,"The selected folder","Violet binder","Amber binder"){return Err("Typing the same filename did not render the chosen folder's distinct document.".into());}
                    let proof=native_probe::snapshot(&u,&out,"folder-document.png")?;
                    let v=serde_json::json!({"pid":std::process::id(),"status":"passed","fresh_blank":true,"previous_bookmark_absent":true,"exact_document":true,"surface":proof});
                    fs::write(out.join("native-folder-receipt.json"),serde_json::to_vec_pretty(&v).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;return Ok(true);
                }
            };step.set(step.get()+1);Ok(false)
        })();let end=match tick{Ok(false)=>return,Ok(true)=>Ok(()),Err(e)=>Err(e)};*status.borrow_mut()=Some(end);let _=slint::quit_event_loop();
    });
    u.run().map_err(|e| e.to_string())?;
    let finished = result
        .borrow_mut()
        .take()
        .ok_or("Native folder test ended early.")?;
    finished
}
