//! Run only when explicitly requested. Unlike --smoke, this requires a real OS window backend.
//! The program interacts only with its own window, temporary profile and chosen output directory.
use super::*;
use slint::{platform::Key, LogicalSize, Model, TimerMode};
use std::{cell::Cell, fs, time::Instant};

fn snapshot(u: &ShellWindow, dir: &Path, name: &str) -> Result<serde_json::Value, String> {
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
fn near_size(u: &ShellWindow, w: f32, h: f32) -> bool {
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
