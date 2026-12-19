//! Native compositor acceptance for the *one window this fixture creates*.
//! This is an opt-in CI/manual test, never a background browser task.
use super::*;
fn marks(u: &ShellWindow) -> Result<(usize, usize), String> {
    let s = u.get_game_squares();
    if s.row_count() != 9 {
        return Err("Game grid does not expose nine cells".into());
    }
    let mut x = 0;
    let mut o = 0;
    for i in 0..9 {
        match s.row_data(i).ok_or("Missing game cell")?.mark.as_str() {
            "X" => x += 1,
            "O" => o += 1,
            "" => {}
            _ => return Err("Unrecognized displayed game mark".into()),
        }
    }
    Ok((x, o))
}
/// Count the high-contrast ink in each cell's interior, not focus/hover
/// outlines. These physical pixels come from our own window snapshot.
fn mark_ink(u: &ShellWindow, png: &Path, cells: [usize; 2]) -> Result<[usize; 2], String> {
    let rgb = image::open(png).map_err(|e| e.to_string())?.to_rgb8();
    let scale = u.window().scale_factor();
    let step = u.get_game_step();
    let mut counts = [0; 2];
    for (out, cell) in counts.iter_mut().zip(cells) {
        let x = u.get_game_left() + (cell % 3) as f32 * step;
        let y = u.get_game_top() + (cell / 3) as f32 * step;
        let l = ((x + step * 0.2) * scale).round() as u32;
        let r = ((x + step * 0.73) * scale).round() as u32;
        let t = ((y + step * 0.2) * scale).round() as u32;
        let b = ((y + step * 0.73) * scale).round() as u32;
        if r > rgb.width() || b > rgb.height() || l >= r || t >= b {
            return Err("Cell ink region outside the native game".into());
        }
        for row in t..b {
            for col in l..r {
                let p = rgb.get_pixel(col, row).0;
                if p[0] > 160 && p[1] > 125 && p[2] > 140 {
                    *out += 1;
                }
            }
        }
    }
    Ok(counts)
}
fn press_cell(u: &ShellWindow, index: usize) {
    let step = u.get_game_step();
    smoke::click(
        u,
        u.get_game_left() + ((index % 3) as f32 + 0.5) * step,
        u.get_game_top() + ((index / 3) as f32 + 0.5) * step,
    );
}
pub(crate) fn run(out: &Path) -> Result<(), String> {
    if out.exists()
        && fs::read_dir(out)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("Native game verification requires a fresh output directory".into());
    }
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let out = out.to_owned();
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let p = Profile(scratch.path().join("disposable-game-profile"));
    let seed = p.built_in()?;
    let (u, _app) = open_native(&seed, Some(p), false)?;
    let owner = u.as_weak();
    let stage = Cell::new(0u8);
    let began = Instant::now();
    let result = Rc::new(RefCell::new(None::<Result<(), String>>));
    let write_result = result.clone();
    let evidence = RefCell::new(Vec::new());
    let ticker = Timer::default();
    ticker.start(TimerMode::Repeated,Duration::from_millis(220),move||{
        if write_result.borrow().is_some(){return;}
        let tick=(||->Result<bool,String>{
            let u=owner.upgrade().ok_or("Game window closed too soon")?;
            if began.elapsed()>Duration::from_secs(30){return Err(format!("Native game timed out at stage {}",stage.get()));}
            if !u.window().is_visible(){return Ok(false);}
            match stage.get(){
                0=>u.window().set_size(LogicalSize::new(840.,620.)),
                1=>{
                    if !near_size(&u,840.,620.){return Ok(false);}
                    smoke::chord(&u,Key::Control,"l");if !u.get_address_focused(){return Err("Native address did not accept focus".into());}
                    for c in model::TIC_TAC_TOE.chars(){smoke::key(&u,c.to_string().into());}smoke::key(&u,Key::Return.into());
                }
                2=>{
                    if !u.get_game_visible()||u.get_game_opened_offline()||u.get_address()!=model::TIC_TAC_TOE||marks(&u)?!=(0,0){return Err("Direct native entry was not a fresh game".into());}
                    evidence.borrow_mut().push(snapshot(&u,&out,"native-game-empty.png")?);press_cell(&u,0);
                }
                3=>{
                    if marks(&u)?!=(1,1){return Err("Native cell click did not draw one player and one machine mark".into());}
                    evidence.borrow_mut().push(snapshot(&u,&out,"native-game-played.png")?);
                    let a=fs::read(out.join("native-game-empty.png")).map_err(|e|e.to_string())?;
                    let b=fs::read(out.join("native-game-played.png")).map_err(|e|e.to_string())?;
                    if a==b{return Err("Cell action produced an unchanged window image".into());}
                    let empty=mark_ink(&u,&out.join("native-game-empty.png"),[0,4])?;let played=mark_ink(&u,&out.join("native-game-played.png"),[0,4])?;
                    if (0..2).any(|i|played[i]<empty[i]+12){return Err(format!("Native screen did not show both drawn marks: {empty:?} -> {played:?}"));}
                    u.window().set_size(LogicalSize::new(540.,430.));
                }
                4=>{
                    if !near_size(&u,540.,430.){return Ok(false);}
                    if marks(&u)?!=(1,1){return Err("Native resize lost the game".into());}
                    evidence.borrow_mut().push(snapshot(&u,&out,"native-game-narrow.png")?);
                    smoke::click(&u,u.get_game_restart_x(),u.get_game_restart_y());
                }
                _=>{
                    if !u.get_game_visible()||marks(&u)?!=(0,0){return Err("Native restart did not clear the board".into());}
                    let info=serde_json::json!({"backend":"Slint Winit","platform":std::env::consts::OS,"capture":"only the fixture's own software-rendered native surface","input":"app-local window events, not physical HID","native_window_resized":true,"direct_address":model::TIC_TAC_TOE,"restart":true,"frames":*evidence.borrow()});
                    fs::write(out.join("native-game-receipt.json"),serde_json::to_vec_pretty(&info).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
                    return Ok(true);
                }
            }stage.set(stage.get()+1);Ok(false)
        })();
        let done=match tick{Ok(false)=>return,Ok(true)=>Ok(()),Err(e)=>Err(e)};*write_result.borrow_mut()=Some(done);let _=slint::quit_event_loop();
    });
    u.run().map_err(|e| e.to_string())?;
    let outcome = result
        .borrow_mut()
        .take()
        .ok_or("Window closed before the native game verification completed")?;
    outcome?;
    println!("PASS native game: a real own Winit compositor surface, typed internal URL, click and bot response, resize and reset. Application-local input only; no human keyboard or user's desktop capture.");
    Ok(())
}
