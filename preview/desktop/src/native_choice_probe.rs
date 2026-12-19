//! Only an explicitly launched CI child gets this temporary local fixture.
//! The Rust side reads the real engine state; it does not simulate UIA actions.
use super::*;
use slint::TimerMode;
use std::{fs, time::Instant};
pub(super) fn run(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if out.join("choice-actions-done.json").exists() {
        return Err("Use a fresh output directory.".into());
    }
    let out = out.to_owned();
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("choice.html");
    fs::write(
        &seed,
        r#"<title>Katakage private choice receipt</title><h1>Local choices</h1>
<p><label><input type="checkbox">Pin fixture</label></p>
<p><label><input type="radio" name="size" checked>Compact fixture</label></p>
<p><label><input type="radio" name="size">Roomy fixture</label></p>
<p><label><input type="checkbox" checked disabled>Locked fixture</label></p>"#,
    )
    .map_err(|e| e.to_string())?;
    let (u, app) = open_native(&seed, None, true)?;
    let owner = u.as_weak();
    let start = Instant::now();
    let done = Rc::new(RefCell::new(None::<Result<(), String>>));
    let state = done.clone();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated,Duration::from_millis(150),move||{
        if state.borrow().is_some(){return;}
        let tick=(||->Result<bool,String>{
            let _u=owner.upgrade().ok_or("Owned choice window closed.")?;
            if start.elapsed()>Duration::from_secs(60){return Err("Timed out waiting for real platform choice actions.".into());}
            let marker=out.join("choice-actions-done.json");
            if !marker.is_file(){return Ok(false);}
            let bytes=fs::read(marker).map_err(|e|e.to_string())?;if bytes.len()>1024{return Err("Invalid external receipt.".into());}
            let value:serde_json::Value=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
            if value.get("pid").and_then(|v|v.as_u64())!=Some(std::process::id() as u64){return Err("Wrong receipt process.".into());}
            let a=app.borrow();let scene=a.scene.as_ref().ok_or("No live choices.")?;
            let v=|name:&str|scene.choices().iter().find(|c|c.label.as_deref()==Some(name)).map(|c|(c.checked,c.disabled));
            if v("Pin fixture")!=Some((true,false))||v("Roomy fixture")!=Some((true,false))||
               v("Compact fixture")!=Some((false,false))||v("Locked fixture")!=Some((true,true)){return Err("Provider actions did not update the ordinary engine state.".into());}
            let result=serde_json::json!({"pid":std::process::id(),"status":"passed","checkbox":true,"selectedRadio":"Roomy fixture","disabledRemainsChecked":true});
            fs::write(out.join("native-choice-receipt.json"),serde_json::to_vec_pretty(&result).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;Ok(true)
        })();let result=match tick {Ok(false)=>return,Ok(true)=>Ok(()),Err(e)=>Err(e)};
        *state.borrow_mut()=Some(result);let _=slint::quit_event_loop();
    });
    u.run().map_err(|e| e.to_string())?;
    let result = done
        .borrow_mut()
        .take()
        .ok_or("Native choice test closed early.")?;
    result
}
