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
    u.window().set_size(LogicalSize::new(800.0, 600.0));
    let out = out.to_owned();
    let od = out.clone();
    let owner = u.as_weak();
    let began = Instant::now();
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
