//! Hosted, opt-in driver for an external test that operates exclusively on this window.
use super::*;
use slint::winit_030::WinitWindowAccessor;
pub(crate) fn run(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if fs::read_dir(out)
        .map_err(|e| e.to_string())?
        .next()
        .is_some()
    {
        return Err("Use a fresh window-controls output directory.".into());
    }
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("notes.html");
    fs::write(
        &seed,
        "<title>Window controls fixture</title><p>Katakage controls check</p>",
    )
    .map_err(|e| e.to_string())?;
    let profile = Profile(tmp.path().join("own-profile"));
    let (u, _app) = open_native(&seed, Some(profile.clone()), true)?;
    let size_requested = Cell::new(false);
    let out = out.to_owned();
    let od = out.clone();
    let owner = u.as_weak();
    let began = Instant::now();
    let diagnosed = Cell::new(false);
    let ready = Rc::new(Cell::new(false));
    let wrote = ready.clone();
    let err = Rc::new(RefCell::new(None::<String>));
    let failure = err.clone();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated,Duration::from_millis(150),move||{
        let r=(||->Result<(),String>{
            if began.elapsed()>Duration::from_secs(55){return Err("Timed out waiting for the owned window's native controls.".into())}
            if wrote.get(){return Ok(())}
            let ui=owner.upgrade().ok_or("Owned window disappeared")?;
            if ui.window().is_visible() && !size_requested.replace(true) {
                ui.window().set_size(LogicalSize::new(800.,600.));return Ok(());
            }
            if began.elapsed()>Duration::from_secs(3) && !diagnosed.replace(true) {
                eprintln!("Owned controls fixture: visible={}, custom={}, standalone={}, actual={:?}, scale={}, nativeDecorated={:?}, title={}",ui.window().is_visible(),ui.get_custom_window_chrome(),ui.get_standalone(),ui.window().size(),ui.window().scale_factor(),ui.window().with_winit_window(|w|w.is_decorated()),ui.get_window_title());
            }
            if !ui.window().is_visible()||!ui.get_custom_window_chrome()||!near_size(&ui,800.,600.){return Ok(())}
            if ui.window().with_winit_window(|w|!w.is_decorated())!=Some(true){return Ok(())}
            let frame=snapshot(&ui,&od,"native-window-controls.png")?;
            let body=serde_json::json!({"pid":std::process::id(),"caption":ui.get_window_title().as_str(),"undecorated":true,"frame":frame});
            let staged=od.join("ready-writing.json"); fs::write(&staged,serde_json::to_vec(&body).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
            fs::rename(staged,od.join("ready.json")).map_err(|e|e.to_string())?;wrote.set(true);Ok(())
        })();
        if let Err(e)=r{*failure.borrow_mut()=Some(e);let _=slint::quit_event_loop();}
    });
    u.run().map_err(|e| e.to_string())?;
    if let Some(msg) = err.borrow_mut().take() {
        return Err(msg);
    }
    if !ready.get() || u.window().is_visible() || profile.read()?.is_none() {
        return Err("Window did not close normally and persist its own fixture session.".into());
    }
    let body = serde_json::json!({"pid":std::process::id(),"closed":true,"saved":true});
    fs::write(
        out.join("closed.json"),
        serde_json::to_vec(&body).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Checks genuine native state on a CI compositor without inspecting or
/// altering any other application. Input events are local to this one surface.
pub(crate) fn component_commands(out: &Path) -> Result<(), String> {
    if out.exists()
        && fs::read_dir(out)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("Use a fresh native controls directory.".into());
    }
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let profile = Profile(tmp.path().join("controls-profile"));
    let seed = profile.built_in()?;
    let (u, _app) = open_native(&seed, Some(profile.clone()), false)?;
    let owner = u.as_weak();
    let done = Rc::new(Cell::new(false));
    let closed = done.clone();
    let err = Rc::new(RefCell::new(None::<String>));
    let failure = err.clone();
    let od = out.to_owned();
    let began = Instant::now();
    let stage = Cell::new(0u8);
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(180), move || {
        let trial = (|| -> Result<(),String> {
            let ui=owner.upgrade().ok_or("Owned window disappeared before Close")?;
            let observed=ui.window().with_winit_window(|w|(w.is_decorated(),w.is_maximized(),w.is_minimized()));
            let Some((frame,max,min))=observed else {return Err("Expected real Winit surface".into())};
            let size=ui.window().size().to_logical(ui.window().scale_factor());
            if began.elapsed()>Duration::from_secs(30) {
                return Err(format!("Native controls timed out: stage {}, logical {}x{}, decorated {}, maximized {}, minimized {:?}, restore-ui {}",stage.get(),size.width,size.height,frame,max,min,ui.get_window_is_maximized()));
            }
            if frame || !ui.get_window_controls_visible() {return Err("System caption and custom controls were not mutually exclusive".into());}
            match stage.get() {
                0=>{if !ui.window().is_visible(){return Ok(())}ui.window().set_size(LogicalSize::new(800.,600.));}
                1=>{if !near_size(&ui,800.,600.)||max {return Ok(())}
                    snapshot(&ui,&od,"native-normal.png")?; smoke::click(&ui,size.width-48.,12.);}
                2=>{if !max||!ui.get_window_is_maximized()||size.width<820. {return Ok(())}
                    snapshot(&ui,&od,"native-maximized.png")?;smoke::click(&ui,size.width-48.,12.);}
                3=>{if max||ui.get_window_is_maximized()||!near_size(&ui,800.,600.){return Ok(())}
                    snapshot(&ui,&od,"native-restored.png")?;smoke::click(&ui,size.width-76.,12.);}
                4=>{if min!=Some(true){return Ok(())}ui.window().set_minimized(false);}
                5=>{if min!=Some(false)||max||!near_size(&ui,800.,600.){return Ok(())}
                    closed.set(true);smoke::click(&ui,size.width-20.,12.);}
                _=>{}
            }
            stage.set(stage.get().saturating_add(1));
            Ok(())
        })();
        if let Err(e)=trial{*failure.borrow_mut()=Some(e);let _=slint::quit_event_loop();}
    });
    u.run().map_err(|e| e.to_string())?;
    if let Some(msg) = err.borrow_mut().take() {
        return Err(msg);
    }
    if !done.get() || u.window().is_visible() || profile.read()?.is_none() {
        return Err("Normal Close did not save its profile and close the window".into());
    }
    println!("PASS native {}: custom/system frame exclusivity, real maximize dimensions and Restore, minimize and unminimize, normal Close with session saved. Coordinates dispatched only to this owned component.",std::env::consts::OS);
    Ok(())
}
