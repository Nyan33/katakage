//! Software-window proof for the opt-in chrome. Callback captures here are not
//! claims that an OS window was minimized/maximized; hosted native tests own that.
use super::*;

const TINTS: [[u8; 3]; 3] = [[228, 183, 118], [145, 189, 229], [238, 137, 174]];
const NEUTRAL: [u8; 3] = [119, 116, 121];
const FOCUS: [u8; 3] = [246, 204, 219];
const OFFSETS: [f32; 3] = [76., 48., 20.];
fn centers(width: f32) -> [f32; 3] {
    OFFSETS.map(|offset| width - offset)
}

fn picture(path: &Path) -> Result<image::RgbImage, String> {
    image::open(path)
        .map(|im| im.to_rgb8())
        .map_err(|e| e.to_string())
}

fn near_color(im: &image::RgbImage, x: f32, scale: f32, color: [u8; 3]) -> usize {
    let a = ((x - 11.) * scale).floor().max(0.) as u32;
    let b = ((x + 11.) * scale).ceil() as u32;
    let h = (23. * scale).ceil() as u32;
    (0..h)
        .flat_map(|y| (a..b).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            x < im.width()
                && y < im.height()
                && im
                    .get_pixel(x, y)
                    .0
                    .iter()
                    .zip(color)
                    .all(|(&c, t)| c.abs_diff(t) <= 5)
        })
        .count()
}

fn mark_pixels(im: &image::RgbImage, center: f32) -> usize {
    let a = (center - 3.) as u32;
    let b = (center + 4.) as u32;
    (10..17)
        .flat_map(|y| (a..b).map(move |x| (x, y)))
        .filter(|&(x, y)| im.get_pixel(x, y).0.iter().all(|&channel| channel <= 105))
        .count()
}

fn center_hover(u: &ShellWindow, x: f32, y: f32) {
    u.window().dispatch_event(WindowEvent::PointerMoved {
        position: LogicalPosition::new(x, y),
    });
}

pub(crate) fn run(out: &Path) -> Result<(), String> {
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("notes.html");
    fs::write(
        &seed,
        "<title>Window chrome fixture</title><p>Local notes</p>",
    )
    .map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &app);
    let commands = Rc::new(RefCell::new(Vec::new()));
    let recorded = commands.clone();
    u.on_window_command(move |which| recorded.borrow_mut().push(which.to_string()));
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(800., 600.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().open_tictactoe();
    let dims = || {
        (
            u.get_page_origin_x(),
            u.get_page_origin_y(),
            u.get_viewport_width(),
            u.get_viewport_height(),
            u.get_game_top(),
            u.get_game_step(),
        )
    };
    let original = dims();
    let centers_100 = centers(800.);
    expect(
        !u.get_window_controls_visible() && u.get_address_top() == 9.,
        "custom controls unexpectedly appeared over existing system decorations",
    )?;
    u.set_custom_window_chrome(true);
    expect(
        u.get_window_controls_visible()
            && u.get_address_top() == 23.
            && dims() == original
            && u.get_address() == model::TIC_TAC_TOE,
        "decorated game viewport/title changed or address overlaps the custom strip",
    )?;
    scene(&off, &u, &app, out, "01-idle-100.png")?;
    let idle = picture(&out.join("01-idle-100.png"))?;
    for (i, x) in centers_100.into_iter().enumerate() {
        expect(
            near_color(&idle, x, 1., NEUTRAL) > 24 && near_color(&idle, x, 1., TINTS[i]) == 0,
            "a triangle is missing or colored at idle",
        )?;
    }

    center_hover(&u, centers_100[0], 12.);
    expect(
        u.get_window_controls_hovered(),
        "hover did not activate the whole group",
    )?;
    scene(&off, &u, &app, out, "02-hover-100.png")?;
    let hovered = picture(&out.join("02-hover-100.png"))?;
    for (i, x) in centers_100.into_iter().enumerate() {
        expect(
            near_color(&hovered, x, 1., TINTS[i]) > 24
                && mark_pixels(&hovered, x) > mark_pixels(&idle, x) + 3,
            &format!("hover did not reveal the right tint and anti-aliased symbol for button {i}"),
        )?;
    }

    center_hover(&u, 180., 12.);
    u.invoke_focus_address();
    for _ in 0..28 {
        key(&u, Key::Tab.into());
        if u.get_window_control_focus() >= 0 {
            break;
        }
    }
    let focus = u.get_window_control_focus();
    expect(
        (0..3).contains(&focus) && !u.get_window_controls_hovered(),
        "Tab cannot focus the controls independently of mouse hover",
    )?;
    scene(&off, &u, &app, out, "03-keyboard-focus-100.png")?;
    let keyboard = picture(&out.join("03-keyboard-focus-100.png"))?;
    expect(
        near_color(&keyboard, centers_100[focus as usize], 1., FOCUS) > 10,
        "keyboard focus has no visible outline",
    )?;
    key(&u, Key::Return.into());
    let button = ["minimize", "maximize", "close"];
    expect(
        commands.borrow().last().map(String::as_str) == Some(button[focus as usize]),
        "Enter did not dispatch the focused window command",
    )?;

    commands.borrow_mut().clear();
    for x in centers_100 {
        click(&u, x, 12.);
    }
    click(&u, 180., 12.);
    click(&u, 180., 1.);
    click(&u, 798., 598.);
    expect(
        commands.borrow().as_slice()
            == [
                "minimize",
                "maximize",
                "close",
                "drag",
                "resize-n",
                "resize-se",
            ],
        &format!(
            "pointer controls/edge/corner routed unexpected commands: {:?}",
            commands.borrow()
        ),
    )?;
    center_hover(&u, centers_100[1], 12.);
    u.set_window_is_maximized(true);
    scene(&off, &u, &app, out, "04-restore-100.png")?;
    let restore = picture(&out.join("04-restore-100.png"))?;
    let max_x = centers_100[1] as u32;
    expect(
        (9..17).any(|y| {
            ((max_x - 5)..(max_x + 5)).any(|x| restore.get_pixel(x, y) != hovered.get_pixel(x, y))
        }),
        "maximized control cannot visually distinguish Restore from Maximize",
    )?;
    commands.borrow_mut().clear();
    click(&u, 798., 598.);
    expect(
        commands.borrow().is_empty(),
        "maximized window still requests border resizing",
    )?;

    u.set_window_is_maximized(false);
    u.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
    u.window().set_size(LogicalSize::new(350., 320.));
    u.invoke_focus_address();
    let centers_125 = centers(350.);
    center_hover(&u, 180., 12.);
    scene(&off, &u, &app, out, "06-narrow-idle-125.png")?;
    let idle_125 = picture(&out.join("06-narrow-idle-125.png"))?;
    expect(
        centers_125.into_iter().enumerate().all(|(i, x)| {
            near_color(&idle_125, x, 1.25, NEUTRAL) > 40
                && near_color(&idle_125, x, 1.25, TINTS[i]) == 0
        }),
        "compact triangles do not remain neutral when idle",
    )?;
    center_hover(&u, centers_125[1], 12.);
    let small = dims();
    expect(
        u.get_game_visible()
            && u.get_game_step() >= 35.
            && u.get_game_restart_y() + 15.
                <= u.get_page_origin_y() + u.get_viewport_height() + 0.5,
        "window strip clipped the minimum-size game or reset target",
    )?;
    scene(&off, &u, &app, out, "05-narrow-hover-125.png")?;
    let compact = picture(&out.join("05-narrow-hover-125.png"))?;
    expect(
        compact.width() >= 437
            && compact.height() >= 400
            && centers_125
                .into_iter()
                .enumerate()
                .all(|(i, x)| near_color(&compact, x, 1.25, TINTS[i]) > 34),
        "custom controls do not render together at fractional DPI",
    )?;
    center_hover(&u, 180., 12.);
    for _ in 0..28 {
        key(&u, Key::Tab.into());
        if u.get_window_control_focus() >= 0 {
            break;
        }
    }
    let focus = u.get_window_control_focus();
    expect(
        (0..3).contains(&focus) && !u.get_window_controls_hovered(),
        "compact keyboard focus is not independent of hover",
    )?;
    scene(&off, &u, &app, out, "07-narrow-focus-125.png")?;
    let keyboard_125 = picture(&out.join("07-narrow-focus-125.png"))?;
    expect(
        near_color(&keyboard_125, centers_125[focus as usize], 1.25, FOCUS) > 12,
        "compact keyboard focus lacks a visible outline",
    )?;
    u.set_custom_window_chrome(false);
    expect(
        dims() == small && u.get_address_top() == 9.,
        "system-decoration geometry differs at minimum size",
    )?;
    u.set_custom_window_chrome(true);
    u.set_standalone(true);
    expect(
        !u.get_window_controls_visible() && u.get_address_top() == 9.,
        "a standalone window was given duplicate window controls",
    )?;
    println!("PASS window chrome: rendered idle/hover/focus/restore, 100% and 125%, actual input commands, common game geometry and standalone opt-out. Software backend only.");
    Ok(())
}

#[cfg(test)]
#[test]
fn window_chrome_visual_and_input() {
    let tmp = tempfile::tempdir().unwrap();
    // Optional explicit destination lets the local authorized test retain its
    // own screenshots; the CI/unit test otherwise uses a disposable directory.
    let wired = std::env::var_os("KATAKAGE_TEST_CHROME_OUTPUT").map(PathBuf::from);
    run(wired.as_deref().unwrap_or(tmp.path())).unwrap();
}
