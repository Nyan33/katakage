//! Observe a real Winit game window from a hosted Windows UIA fixture.
//! An independent OS provider supplies the square and reset button actions.
use super::*;
use slint::{platform::Key, LogicalSize, Model, TimerMode};
use std::{cell::Cell, fs, time::Instant};

const WINDOW: &str = "Tic-tac-toe | Katakage";

fn record(out: &Path, name: &str, body: serde_json::Value) -> Result<(), String> {
    let tmp = out.join("game-provider.writing");
    let bytes = serde_json::to_vec_pretty(&body).map_err(|e| e.to_string())?;
    fs::write(&tmp, bytes)
        .and_then(|_| fs::rename(&tmp, out.join(name)))
        .map_err(|e| e.to_string())
}

pub(super) fn run(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    if fs::read_dir(out)
        .map_err(|e| e.to_string())?
        .next()
        .is_some()
    {
        return Err("Use an empty Windows game-provider output directory.".into());
    }
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("notes.html");
    fs::write(
        &seed,
        "<title>Katakage game provider fixture</title><p>Local fixture</p>",
    )
    .map_err(|e| e.to_string())?;
    let (u, a) = open_native(&seed, Some(Profile(tmp.path().join("profile"))), true)?;
    u.window().set_size(LogicalSize::new(900., 620.));
    let out = out.to_owned();
    let owner = u.as_weak();
    let began = Instant::now();
    let step = Cell::new(0u8);
    let status = Rc::new(RefCell::new(None::<Result<(), String>>));
    let state = status.clone();
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_millis(120), move || {
        if state.borrow().is_some() {
            return;
        }
        let tick = (|| -> Result<bool, String> {
            let u = owner.upgrade().ok_or("Owned game window closed.")?;
            if began.elapsed() > Duration::from_secs(52) {
                return Err(format!("Windows game provider timed out at stage {}.", step.get()));
            }
            if step.get() == 0 {
                if !u.window().is_visible() || !native_probe::near_size(&u, 900., 620.) {
                    return Ok(false);
                }
                // Enter the exact route with the shell's ordinary address input.
                smoke::chord(&u, Key::Control, "l");
                for ch in model::TIC_TAC_TOE.chars() {
                    smoke::key(&u, ch.to_string().into());
                }
                smoke::key(&u, Key::Return.into());
                step.set(1);
                return Ok(false);
            }
            if !(u.get_game_visible()
                && !u.get_game_opened_offline()
                && u.get_window_title() == WINDOW
                && u.get_address() == model::TIC_TAC_TOE
                && a.borrow().browser.active().address() == model::TIC_TAC_TOE
                && u.get_game_step() > 35.)
            {
                return Err("The native fixture did not expose a playable game through its own address.".into());
            }
            let rows = u.get_game_squares();
            if rows.row_count() != 9 {
                return Err("The game did not expose exactly nine squares.".into());
            }
            let b = (0..9).map(|i| rows.row_data(i).unwrap().mark).collect::<Vec<_>>();
            let nonempty = b.iter().filter(|v| !v.is_empty()).count();
            match step.get() {
                1 => {
                    if nonempty != 0 {
                        return Err("The game already had an occupied square.".into());
                    }
                    record(&out, "game-provider-ready.json", serde_json::json!({
                        "pid":std::process::id(), "title":WINDOW, "address":model::TIC_TAC_TOE,
                        "native_window_visible":true, "empty":true
                    }))?;
                    step.set(2);
                }
                2 => {
                    if nonempty == 0 {
                        return Ok(false);
                    }
                    if b[0] != "X" || nonempty != 2 || b.iter().filter(|v| v.as_str()=="O").count() != 1
                        || rows.row_data(0).unwrap().playable
                    {
                        return Err("The OS action did not play the expected X and exactly one bot O.".into());
                    }
                    record(&out, "game-provider-moved.json", serde_json::json!({
                        "pid":std::process::id(), "exact_square":true, "bot_replied_once":true
                    }))?;
                    step.set(3);
                }
                _ => {
                    if nonempty != 0 {
                        return Ok(false);
                    }
                    if u.get_game_finished() || u.get_game_status() != "Your turn (X)"
                        || (0..9).any(|i| !rows.row_data(i).unwrap().playable)
                    {
                        return Err("Reset did not restore the full playable board and turn status.".into());
                    }
                    record(&out, "game-provider-receipt.json", serde_json::json!({
                        "pid":std::process::id(), "status":"passed",
                        "address":model::TIC_TAC_TOE, "new_game_empty":true, "turn_restored":true
                    }))?;
                    return Ok(true);
                }
            }
            Ok(false)
        })();
        let finished = match tick {
            Ok(false) => return,
            Ok(true) => Ok(()),
            Err(e) => Err(e),
        };
        *state.borrow_mut() = Some(finished);
        let _ = slint::quit_event_loop();
    });
    u.run().map_err(|e| e.to_string())?;
    let result = status
        .borrow_mut()
        .take()
        .ok_or("The Windows game fixture stopped early.")?;
    result
}
