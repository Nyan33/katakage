//! Optional private local-app test. This backend must expose two different
//! real window handles. Never enumerate windows or inject input outside the
//! two handles that the current process created in its disposable profile.
use super::*;
use raw_window_handle::HasWindowHandle;
use slint::{platform::Key, LogicalSize, Model, TimerMode};
use std::{cell::Cell, fs, time::Instant};

pub fn run(out: &Path) -> Result<(), String> {
    let out = out.to_owned();
    fs::create_dir(&out).map_err(|e| format!("The output directory must be new: {e}"))?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = tmp.path().join("notes");
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    let seed = root.join("guide.html");
    fs::write(&seed,"<title>Field notes</title><meta name='application-name' content='Field Reader'><h1>Native window one</h1><a href='chapter.html'>Go to chapter</a>").and_then(|_|fs::write(root.join("chapter.html"),"<title>Chapter two</title><h1>Native window two</h1>")).map_err(|e|e.to_string())?;
    let (parent, app) = open_native(&seed, Some(Profile(tmp.path().join("profile"))), true)?;
    let owner = parent.as_weak();
    let began = Instant::now();
    let step = Cell::new(0);
    let last_reported = Cell::new(u8::MAX);
    let result = Rc::new(RefCell::new(None::<Result<(), String>>));
    let finished = result.clone();
    let captures = RefCell::new(Vec::new());
    let ticker = Timer::default();
    ticker.start(TimerMode::Repeated,Duration::from_millis(170),move||{
        if finished.borrow().is_some(){return;}
        let attempt=(||->Result<bool,String>{
            let u=owner.upgrade().ok_or("Browser window disappeared")?;
            if began.elapsed()>Duration::from_secs(30){return Err(format!("Native app window did not finish stage {}",step.get()));}
            if !u.window().is_visible(){return Err("Browser closed with child".into());}
            let child=|| app.borrow().opened_apps.first().map(|(_,w)|w.clone_strong()).ok_or_else(||"No second Winit window".to_owned());
            if last_reported.replace(step.get())!=step.get(){
                let size=u.window().size();let tex=u.get_page_image().size();
                let child_geometry=app.borrow().opened_apps.first().map(|(_,w)| (w.window().size(),w.get_page_image().size(),w.get_page_surface_ready()));
                eprintln!("Native local app stage {} parent={:?} texture={:?} ready={} child={:?}",step.get(),size,tex,u.get_page_surface_ready(),child_geometry);
            }
            match step.get(){
                0=>u.window().set_size(LogicalSize::new(850.,600.)),
                1=>{
                    if !native_probe::near_size(&u,850.,600.){return Ok(false);}
                    if !u.get_address().ends_with("guide.html"){return Err("Wrong initial browser document".into());}
                    smoke::click(&u,26.,546.);
                    smoke::click_app_menu(&u,"apps")?; smoke::click_app_menu(&u,"install-app")?;
                    if u.get_app_name()!="Field Reader"{return Err("No page-authored install name".into());}
                    smoke::click_app_menu(&u,"app-identity:isolated")?; smoke::click_app_menu(&u,"confirm-app")?;
                    let id=app.borrow().browser.apps.first().ok_or("App not registered")?.id;
                    smoke::click_app_menu(&u,&format!("launch-app:{id}"))?;
                }
                2=>{
                    let c=child()?;
                    if !c.window().is_visible(){return Ok(false);}
                    let a=u.window().window_handle();let b=c.window().window_handle();
                    if a.window_handle().map_err(|e|e.to_string())?.as_raw()==b.window_handle().map_err(|e|e.to_string())?.as_raw(){return Err("Window handles are identical".into());}
                    if c.get_window_title()!="Field Reader"||!c.get_standalone()||c.get_app_icon().size().width==0{return Err("Incorrect app identity".into());}
                    c.window().set_size(LogicalSize::new(660.,420.));
                }
                3=>{
                    let c=child()?;
                    if !native_probe::near_size(&c,660.,420.)||c.get_viewport_width()<657.{return Ok(false);}
                    if !native_probe::near_size(&u,850.,600.){return Err("Child resize leaked to parent".into());}
                    captures.borrow_mut().push(native_probe::snapshot(&u,&out,"native-app-browser.png")?);
                    captures.borrow_mut().push(native_probe::snapshot(&c,&out,"native-app-window.png")?);
                    let items=c.get_page_semantics();
                    let link=(0..items.row_count()).filter_map(|i|items.row_data(i)).find(|r|r.name=="Go to chapter"&&r.actionable).ok_or("No visible chapter link in child")?;
                    smoke::click(&c,link.left as f32+2.,link.top as f32+2.);
                }
                4=>{
                    let c=child()?;
                    if !c.get_address().ends_with("chapter.html")||!u.get_address().ends_with("guide.html"){return Err("App navigation did not stay in its own window".into());}
                    captures.borrow_mut().push(native_probe::snapshot(&c,&out,"native-app-chapter.png")?);
                    smoke::chord(&c,if cfg!(target_os="macos"){Key::Meta}else{Key::Control},"w");
                }
                _=>{
                    if child()?.window().is_visible()||!u.window().is_visible()||!u.get_address().ends_with("guide.html"){return Err("Closing app did not preserve the browser".into());}
                    let data=serde_json::json!({"backend":"Slint Winit","platform":std::env::consts::OS,"distinct_native_handles":true,"parent_survived_child_close":true,"scope":"two disposable local documents; no public network, OS installer or accounts","input":"app-local window events, not physical HID","frames":&*captures.borrow()});
                    fs::write(out.join("native-app-windows.json"),serde_json::to_vec_pretty(&data).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                    return Ok(true);
                }
            }
            step.set(step.get()+1);Ok(false)
        })();
        let status=match attempt {Ok(false)=>return,Ok(true)=>Ok(()),Err(e)=>Err(e)};
        *finished.borrow_mut()=Some(status);let _=slint::quit_event_loop();
    });
    parent.run().map_err(|e| e.to_string())?;
    let done = result
        .borrow_mut()
        .take()
        .ok_or("Native app window test ended before verification")?;
    done?;
    println!("PASS native local app: distinct real handles, independently sized and painted windows, and child-only navigation and close.");
    Ok(())
}
