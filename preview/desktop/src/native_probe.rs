//! Run only when explicitly requested. Unlike --smoke, this requires a real OS window backend.
//! The program interacts only with its own window, temporary profile and chosen output directory.
use super::*;

pub(super) mod game;
pub(super) mod window_controls;
use slint::{platform::Key, LogicalSize, Model, TimerMode};
use std::{cell::Cell, fs, time::Instant};

pub(super) fn snapshot(
    u: &ShellWindow,
    dir: &Path,
    name: &str,
) -> Result<serde_json::Value, String> {
    let win = u.window();
    if !win.is_visible() {
        return Err("The native window was never visible.".into());
    }
    let actual = win.size();
    let px = win
        .take_snapshot()
        .map_err(|e| format!("Native window snapshot unavailable: {e}"))?;
    if (px.width(), px.height()) != (actual.width, actual.height)
        || actual.width < 250
        || actual.height < 240
    {
        return Err(format!(
            "Window surface {:?} did not match compositor geometry {:?}",
            (px.width(), px.height()),
            actual
        ));
    }
    let bytes = px.as_bytes();
    let sample_step = (bytes.len() / 4 / 75_000).max(1);
    let mut colors = std::collections::BTreeSet::new();
    for p in bytes.chunks_exact(4).step_by(sample_step) {
        colors.insert([p[0], p[1], p[2]]);
        if colors.len() > 64 {
            break;
        }
    }
    if colors.len() < 16 {
        return Err(format!(
            "Native capture {name} has no meaningful painted content."
        ));
    }
    image::save_buffer(
        dir.join(name),
        bytes,
        px.width(),
        px.height(),
        image::ColorType::Rgba8,
    )
    .map_err(|e| e.to_string())?;
    Ok(
        serde_json::json!({"file":name,"physical_width":actual.width,"physical_height":actual.height,"scale":win.scale_factor(),"distinct_sample_colors_at_least":colors.len(),"title":u.get_window_title().as_str()}),
    )
}
pub(super) fn near_size(u: &ShellWindow, w: f32, h: f32) -> bool {
    let win = u.window();
    let s = win.size();
    let k = win.scale_factor();
    (s.width as f32 / k - w).abs() < 4. && (s.height as f32 / k - h).abs() < 4.
}
pub fn run(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let out = out.to_path_buf();
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let p = Profile(scratch.path().join("disposable-native-profile"));
    let seed = p.built_in()?;
    let (u, _app) = open_native(&seed, Some(p), false)?;
    let weak = u.as_weak();
    let step = Rc::new(Cell::new(0u8));
    let evidence = Rc::new(RefCell::new(Vec::new()));
    let result = Rc::new(RefCell::new(None::<Result<(), String>>));
    let result_for_timer = result.clone();
    let began = Instant::now();
    let ticker = Timer::default();
    ticker.start(TimerMode::Repeated,Duration::from_millis(220),move||{
        if result_for_timer.borrow().is_some(){return;}
        let tick=(||->Result<bool,String>{
            let u=weak.upgrade().ok_or("Native window closed unexpectedly")?;
            if began.elapsed()>Duration::from_secs(30) {
                return Err(format!("Native window stopped at stage {} (received {:?}, scale {}).",step.get(),u.window().size(),u.window().scale_factor()));
            }
            match step.get() {
                0=>{if !u.window().is_visible(){return Ok(false);}u.window().set_size(LogicalSize::new(980.,650.));},
                1=>{
                    if !near_size(&u,980.,650.){return Ok(false);}
                    if !u.get_is_new() || !u.get_address_focused(){return Err("Native new tab did not give its address field focus.".into());}
                    evidence.borrow_mut().push(snapshot(&u,&out,"native-new-tab.png")?);
                    for c in "index.html".chars(){smoke::key(&u,c.to_string().into());}smoke::key(&u,Key::Return.into());
                },
                2=>{
                    if !u.get_window_title().contains("Lightwell"){return Err("Native input did not open the fixture.".into());}
                    evidence.borrow_mut().push(snapshot(&u,&out,"native-document.png")?);
                    smoke::click(&u,82.,28.);
                    if !u.get_is_new(){return Err("Native shell Back callback did not navigate.".into());}
                    u.window().set_size(LogicalSize::new(390.,520.));
                },
                3=>{
                    if !near_size(&u,390.,520.){return Ok(false);}
                    if !u.get_compact(){return Err("Native resize did not produce compact rail.".into());}
                    smoke::chord(&u,if cfg!(target_os="macos"){Key::Meta}else{Key::Control},"t");
                    if !u.get_address_focused()||u.get_tabs().row_count()!=2{return Err("Native new tab lost keyboard focus.".into());}
                    for c in "study.html".chars(){smoke::key(&u,c.to_string().into());}smoke::key(&u,Key::Return.into());
                },
                _=>{
                    if !u.get_window_title().contains("Study"){return Err("Second local page was not loaded.".into());}
                    evidence.borrow_mut().push(snapshot(&u,&out,"native-narrow.png")?);
                    let info=serde_json::json!({"platform":std::env::consts::OS,"backend":"Slint Winit","renderer":"software",
                      "capture":"own window surface, no desktop screenshot","input":"app-local window event dispatch, not physical HID or OS input injection",
                      "frames":&*evidence.borrow()});
                    fs::write(out.join("native-receipt.json"),serde_json::to_vec_pretty(&info).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                    return Ok(true);
                }
            }
            step.set(step.get()+1);Ok(false)
        })();
        let finished=match tick {Ok(false)=>return,Ok(true)=>Ok(()),Err(e)=>Err(e)};
        *result_for_timer.borrow_mut()=Some(finished);
        let _=slint::quit_event_loop();
    });
    u.run().map_err(|e| e.to_string())?;
    let done = result
        .borrow_mut()
        .take()
        .ok_or("OS closed the native window before all checks ran.")?;
    done?;
    println!("PASS native window: {} Winit software window, OS resize notifications, own-surface captures, app-local navigation inputs and real disposable profile. Not a physical keyboard, screen reader or platform file-picker test.",std::env::consts::OS);
    Ok(())
}
/// Uses the ordinary OS file chooser. An owner-scoped UI test driver selects the
/// supplied disposable fixture; without an actual selection this route must fail.
pub fn chooser_driver(out: &Path) -> Result<(), String> {
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let out = out.to_path_buf();
    let profile = Profile(scratch.path().join("test-profile"));
    let seed = profile.built_in()?;
    let selected = seed
        .parent()
        .ok_or("Missing test fixture root")?
        .join("Native chooser sample.html");
    fs::write(
        &selected,
        "<title>Chosen by native dialog</title><h1>Native picker receipt</h1>",
    )
    .map_err(|e| e.to_string())?;
    // Observe the *actual* rfd return without changing it or looking up any
    // external path. Diagnostics use equality/booleans, never raw filenames.
    struct Observed {
        expected: PathBuf,
        result: Rc<RefCell<Option<serde_json::Value>>>,
    }
    impl picker::DocumentPicker for Observed {
        fn pick(
            &self,
            u: &ShellWindow,
            dir: &Path,
            k: picker::Kind,
            done: Box<dyn FnOnce(Option<PathBuf>)>,
        ) -> Result<(), String> {
            let expected = self.expected.clone();
            let result = self.result.clone();
            let initial_dir = dir.to_owned();
            picker::SystemPicker.pick(u,dir,k,Box::new(move |item| {
                let p=item.as_deref();
                *result.borrow_mut()=Some(serde_json::json!({
                    "returned_path":p.is_some(),
                    "absolute":p.is_some_and(Path::is_absolute),
                    "regular_html_suffix":p.is_some_and(katakage::resource::is_html),
                    "expected_leaf":p.and_then(Path::file_name)==expected.file_name(),
                    "initial_folder_spelling":p.and_then(Path::parent)==Some(initial_dir.as_path()),
                    "fixture_folder_spelling":p.and_then(Path::parent)==expected.parent()
                }));
                done(item);
            }))
        }
    }
    let returned = Rc::new(RefCell::new(None));
    let watch = Rc::new(Observed {
        expected: selected.clone(),
        result: returned.clone(),
    });
    let (u, app) = open_native_with_picker(&seed, Some(profile), false, watch)?;
    let owner = u.as_weak();
    let began = Instant::now();
    let done = Rc::new(RefCell::new(None::<Result<(), String>>));
    let state = done.clone();
    let opened = Cell::new(false);
    let picker_stage = Cell::new("");
    let ticker = Timer::default();
    ticker.start(TimerMode::Repeated,Duration::from_millis(150),move || {
        if state.borrow().is_some() {return;}
        let tick=(||->Result<bool,String>{
            let u=owner.upgrade().ok_or("Native owner closed before the dialog completed")?;
            if began.elapsed()>Duration::from_secs(55){return Err("Timed out waiting for the real OS chooser to select the supplied fixture.".into());}
            if !u.window().is_visible(){return Ok(false);}
            if !opened.replace(true) {
                let request=serde_json::json!({"pid":std::process::id(),"filename":selected,"dialog_title":"Open HTML in this workspace"});
                let temp=out.join("request.writing");fs::write(&temp,serde_json::to_vec(&request).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                fs::rename(&temp,out.join("request.json")).map_err(|e|e.to_string())?;
                // Drive the same command as Menu → Open local document; the separate keyboard
                // smoke covers Ctrl/Cmd+O. This test is intentionally about the actual OS modal.
                u.invoke_action("choose-document".into());
                return Ok(false);
            }
            let pending=app.borrow().pending_document.is_some();
            let stage=if pending{"requested-and-pending"}else{"returned-to-application"};
            if picker_stage.replace(stage)!=stage {
                // Transport only coarse state, never absolute paths, document content or a desktop capture.
                let marker=serde_json::json!({"pid":std::process::id(),"stage":stage,"scope":"owned test process"});
                fs::write(out.join(format!("chooser-{stage}.json")),serde_json::to_vec(&marker).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            }
            if pending{return Ok(false);}
            {
                let app=app.borrow();
                let expected=selected.canonicalize().map_err(|e|e.to_string())?;
                let model_title=app.browser.active().title=="Chosen by native dialog";
                let model_address=app.browser.active().address()=="katakage://local/Native%20chooser%20sample.html";
                let chrome_title=u.get_window_title()=="Chosen by native dialog | Katakage";
                let chrome_address=u.get_address()=="katakage://local/Native%20chooser%20sample.html";
                let opened=app.view.as_ref().is_some_and(|v|v.local_path()==Some(expected.as_path()));
                let body=app.scene.as_ref().is_some_and(|s|!s.find("Native picker receipt",1).is_empty());
                let category=match app.notice.as_str() {
                    ""=>"none",
                    n if n.starts_with("Choose an .html")=>"not-html",
                    n if n.starts_with("Choose a document inside")=>"outside-folder-spelling",
                    n if n.starts_with("The selected document is no longer")=>"missing",
                    n if n.starts_with("The selected document is outside")=>"outside-canonical-folder",
                    n if n.starts_with("Choose a regular HTML")=>"not-regular",
                    n if n.starts_with("The active tab changed")=>"stale-ticket",
                    n if n.starts_with("Could not save")=>"profile-write",
                    _=>"other"
                };
                let diag=serde_json::json!({"callback":*returned.borrow(),"app_notice":category,
                    "model_title":model_title,"model_address":model_address,"chrome_title":chrome_title,
                    "chrome_address":chrome_address,"exact_canonical_file":opened,"rendered_body":body});
                fs::write(out.join("chooser-app-observation.json"),serde_json::to_vec(&diag).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                if !model_title || !model_address || !chrome_title || !chrome_address || !opened || !body {
                    return Err(format!("The system chooser did not open and render its exact fixture: {diag}"));
                }
            }
            let frame=snapshot(&u,&out,"native-chosen.png")?;
            let receipt=serde_json::json!({"status":"passed","pid":std::process::id(),"scope":"disposable local HTML","surface":frame});
            fs::write(out.join("native-chooser-receipt.json"),serde_json::to_vec_pretty(&receipt).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            Ok(true)
        })();
        let finished=match tick {Ok(false)=>return,Ok(true)=>Ok(()),Err(e)=>Err(e)};
        *state.borrow_mut()=Some(finished);let _=slint::quit_event_loop();
    });
    u.run().map_err(|e| e.to_string())?;
    let r = done
        .borrow_mut()
        .take()
        .ok_or("Native dialog test did not complete")?;
    r?;
    println!(
        "PASS native file chooser: real dialog selection opened the expected local file on {}.",
        std::env::consts::OS
    );
    Ok(())
}
/// Exercised by a platform accessibility client, never by internally simulating the actions.
pub fn accessibility_driver(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("tree-verified.json").exists() {
        return Err("Use a fresh output directory".into());
    }
    let out = out.to_path_buf();
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let profile = Profile(scratch.path().join("isolated-provider-profile"));
    let seed = profile.built_in()?;
    let (u, app) = open_native(&seed, Some(profile), false)?;
    let owner = u.as_weak();
    let began = Instant::now();
    let done = Rc::new(RefCell::new(None::<Result<(), String>>));
    let state = done.clone();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated,Duration::from_millis(150),move ||{
        if state.borrow().is_some(){return;}
        let tick=(||->Result<bool,String>{
            let u=owner.upgrade().ok_or("Native accessibility owner closed")?;
            if began.elapsed()>Duration::from_secs(90){return Err("No external accessibility verification within timeout".into());}
            let marker=out.join("tree-verified.json");if !marker.is_file(){return Ok(false);}
            let data=fs::read(marker).map_err(|e|e.to_string())?;
            if data.len()>16*1024{return Err("Invalid accessibility receipt size".into());}
            let v:serde_json::Value=serde_json::from_slice(&data).map_err(|e|e.to_string())?;
            if v.get("pid").and_then(|v|v.as_u64())!=Some(std::process::id() as u64){return Err("Accessibility receipt PID mismatch".into());}
            let has_two=u.get_tabs().row_count()==2;
            if !has_two || app.borrow().panel!="settings"{return Ok(false);}
            let capture=snapshot(&u,&out,"native-settings-from-provider.png")?;
            let proof=serde_json::json!({"pid":std::process::id(),"status":"passed","tabs":2,"panel":"settings","surface":capture});
            fs::write(out.join("native-a11y-receipt.json"),serde_json::to_vec_pretty(&proof).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            Ok(true)
        })();let result=match tick{Ok(false)=>return,Ok(true)=>Ok(()),Err(e)=>Err(e)};
        *state.borrow_mut()=Some(result);let _=slint::quit_event_loop();
    });
    u.run().map_err(|e| e.to_string())?;
    let r = done
        .borrow_mut()
        .take()
        .ok_or("Native accessibility test closed prematurely")?;
    r?;
    println!("PASS native accessibility: external client invoked native browser controls; actual shell opened the second tab and settings.");
    Ok(())
}

/// Only the accessibility client manipulates the UI. A draft must not navigate;
/// clicking the proposed fixture must open the precise local file in the same tab.
pub fn field_driver(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if ["draft.json", "native-field-receipt.json"]
        .iter()
        .any(|name| out.join(name).exists())
    {
        return Err("Use a fresh field output directory.".into());
    }
    let out = out.to_path_buf();
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let profile = Profile(scratch.path().join("provider-edit-test-profile"));
    let seed = profile.built_in()?;
    let expected = seed
        .parent()
        .ok_or("Missing fixture root")?
        .join("study.html")
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let (u, app) = open_native(&seed, Some(profile), false)?;
    let owner = u.as_weak();
    let began = Instant::now();
    let first = Rc::new(Cell::new(false));
    let done = Rc::new(RefCell::new(None::<Result<(), String>>));
    let state = done.clone();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated,Duration::from_millis(100),move ||{
        if state.borrow().is_some(){return;}
        let tick=(||->Result<bool,String>{
            let u=owner.upgrade().ok_or("Native input owner closed")?;
            if began.elapsed()>Duration::from_secs(60){return Err("External editor/suggestion test did not complete".into());}
            let b=app.borrow();
            if !first.get(){
                if u.get_address().as_str()!="Café 図書館" {return Ok(false);}
                if b.complete.source!=1 || !u.get_is_new() || u.get_tabs().row_count()!=1 ||
                    !b.complete.list.is_empty() {return Err("The provider edit did not stay an unsubmitted local address draft.".into());}
                let mark=serde_json::json!({"pid":std::process::id(),"draft":true});
                fs::write(out.join("draft.tmp"),mark.to_string()).and_then(|_|fs::rename(out.join("draft.tmp"),out.join("draft.json"))).map_err(|e|e.to_string())?;
                first.set(true);return Ok(false);
            }
            if u.get_is_new(){return Ok(false);}
            let v=b.view.as_ref().ok_or("Native completion returned no document.")?;
            if v.local_path()!=Some(expected.as_path()) || u.get_tabs().row_count()!=1 || !b.scene.as_ref().is_some_and(|s|!s.find("Field study",1).is_empty()){
                return Err("The provider did not open the exact local study in the original tab.".into());
            }
            let p=serde_json::json!({"pid":std::process::id(),"status":"passed","draft_non_ascii":true,"single_tab":true,"exact_local_document":true,"rendered_body":true});
            fs::write(out.join("native-field-receipt.json"),p.to_string()).map_err(|e|e.to_string())?;
            Ok(true)
        })();let result=match tick{Ok(false)=>return,Ok(true)=>Ok(()),Err(e)=>Err(e)};
        *state.borrow_mut()=Some(result);let _=slint::quit_event_loop();
    });
    u.run().map_err(|e| e.to_string())?;
    let result = done
        .borrow_mut()
        .take()
        .ok_or("Native edit test closed prematurely.")?;
    result?;
    println!("PASS external provider changed a Unicode address draft, then selected a local result in the original tab.");
    Ok(())
}
