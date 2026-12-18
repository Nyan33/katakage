//! Runs the exact generated desktop component, its input dispatcher and the ordinary app callbacks.
//! This path deliberately uses no display server. It is not a claim about a native desktop run.
use super::*;
use slint::{
    platform::{
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        Key, Platform, PointerEventButton, WindowAdapter, WindowEvent,
    },
    LogicalPosition, LogicalSize, Model, PhysicalSize, SharedString,
};
use std::fs;
struct Offscreen(Rc<MinimalSoftwareWindow>);
impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}
fn key(ui: &ShellWindow, k: SharedString) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: k.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: k });
}
fn chord(ui: &ShellWindow, modifier: Key, k: &str) {
    let m: SharedString = modifier.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: m.clone() });
    key(ui, k.into());
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: m });
}
fn click(ui: &ShellWindow, x: f32, y: f32) {
    let p = LogicalPosition::new(x, y);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: p });
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: p,
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: p,
        button: PointerEventButton::Left,
    });
}
fn scene(
    win: &MinimalSoftwareWindow,
    ui: &ShellWindow,
    a: &Rc<RefCell<App>>,
    out: &Path,
    file: &str,
) -> Result<(), String> {
    slint::platform::update_timers_and_animations();
    {
        let mut app = a.borrow_mut();
        app.new_tab_art();
        app.paint(false);
    }
    let sz = ui.window().size();
    let mut px = vec![Rgb8Pixel::default(); (sz.width * sz.height) as usize];
    ui.window().request_redraw();
    let ok = win.draw_if_needed(|r| {
        r.render(&mut px, sz.width as usize);
    });
    if !ok {
        return Err("No rendered frame".into());
    }
    let rgb: Vec<u8> = px.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    image::save_buffer(
        out.join(file),
        &rgb,
        sz.width,
        sz.height,
        image::ColorType::Rgb8,
    )
    .map_err(|e| e.to_string())
}
fn expect(v: bool, msg: &str) -> Result<(), String> {
    if v {
        Ok(())
    } else {
        Err(format!("Desktop smoke: {msg}"))
    }
}
pub fn run(seed: &Path, out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let a = Rc::new(RefCell::new(App::new(&u, seed, false)?));
    let session = tempfile::tempdir().map_err(|e| e.to_string())?;
    a.borrow_mut()
        .bind_profile(Profile(session.path().join("profile")), false);
    wire(&u, &a);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(PhysicalSize::new(1080, 720));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    a.borrow_mut().sync_views(true);
    a.borrow_mut().new_tab_art();
    u.invoke_focus_address();
    expect(
        u.get_address_focused(),
        "new tab did not focus native editable address field",
    )?;
    scene(&off, &u, &a, out, "minimal.png")?;
    // Model a completed native file pick by supplying its local path. Decoder, worker, start-up
    // focus, persistence and shared view update are the same production code as a real pick.
    let sample = session.path().join("test-skyline.png");
    image::RgbImage::from_fn(160, 105, |x, y| {
        image::Rgb([
            if x < 75 { 239 } else { 24 },
            if y < 50 { 226 } else { 51 },
            153,
        ])
    })
    .save(&sample)
    .map_err(|e| e.to_string())?;
    newtab::load_photo(&a, sample.clone(), false);
    for c in "index.".chars() {
        key(&u, c.to_string().into());
    }
    let until = std::time::Instant::now() + Duration::from_secs(8);
    while a.borrow().settings.photo_name.is_none() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
        slint::platform::update_timers_and_animations();
    }
    expect(
        u.get_address_focused() && u.get_address().as_str() == "index.",
        "wallpaper replaced early address text/focus",
    )?;
    expect(
        a.borrow().settings.photo_name.as_deref() == Some("test-skyline.png"),
        "local photo did not finish processing",
    )?;
    expect(
        session.path().join("profile/wallpaper.jpg").is_file(),
        "local normalized wallpaper was not persisted",
    )?;
    for c in "html".chars() {
        key(&u, c.to_string().into());
    }
    expect(
        u.get_address().as_str() == "index.html",
        "early typed text did not reach address bar",
    )?;
    key(&u, Key::Return.into());
    expect(
        u.get_window_title().contains("Lightwell"),
        "typed local address did not navigate",
    )?;
    scene(&off, &u, &a, out, "document.png")?;
    let (rx, ry) = {
        let b = a.borrow();
        let r = &b
            .scene
            .as_ref()
            .and_then(|v| v.links.first())
            .ok_or("Missing fixture link")?
            .0;
        (r.x + 2, r.y + 2)
    };
    click(&u, 65. + rx as f32, 65. + ry as f32);
    expect(
        u.get_window_title().contains("Study"),
        "click did not open engine hit target",
    )?;
    click(&u, 82., 28.);
    expect(
        u.get_window_title().contains("Lightwell"),
        "back button did not restore fixture",
    )?;
    chord(&u, Key::Control, "t");
    expect(
        u.get_is_new() && u.get_address_focused(),
        "Ctrl+T did not open and focus a fresh tab",
    )?;
    expect(
        u.get_tabs().row_count() == 2,
        "new tab did not retain the old tab",
    )?;
    click(&u, 28., 660.);
    expect(
        u.get_panel().as_str() == "menu",
        "lower sidebar ellipsis did not open menu",
    )?;
    click(&u, 95., 635.);
    expect(
        u.get_panel().as_str() == "settings",
        "Menu → New tab settings did not open",
    )?;
    let card = |x: f32, y: f32| click(&u, u.get_settings_left() + x, u.get_settings_top() + y);
    // Round is the second of four font tiles in the first row.
    card(143., 162.);
    expect(
        a.borrow().settings.face == profile::Face::Round && u.get_has_width() && u.get_has_weight(),
        "clicking Round did not expose actual variable axes",
    )?;
    let old = a.borrow().settings.width;
    card(259., 309.);
    expect(
        a.borrow().settings.width != old,
        "clicking the width slider did not change the font",
    )?;
    card(193., 364.);
    expect(
        a.borrow().settings.time_format == profile::TimeFormat::Twelve,
        "12-hour format control did not work",
    )?;
    scene(&off, &u, &a, out, "appearance.png")?;
    card(241., 448.);
    expect(
        !u.get_custom_photo()
            && sample.is_file()
            && !session.path().join("profile/wallpaper.jpg").exists(),
        "Reset did not remove only the app's local copy",
    )?;
    scene(&off, &u, &a, out, "clock-settings.png")?;
    card(83., 85.);
    expect(u.get_classic(), "Classic layout control did not switch")?;
    card(337., 24.);
    expect(
        u.get_panel().is_empty(),
        "Close settings did not dismiss the card",
    )?;
    scene(&off, &u, &a, out, "classic.png")?;
    // Persisted application state must be independent of the window. Reopen using production bind.
    let before = a.borrow().browser.active().id;
    let mut again = App::new(&u, seed, false)?;
    again.bind_profile(Profile(session.path().join("profile")), false);
    expect(
        again.browser.active().id == before
            && again.browser.tabs.len() == 2
            && again.classic
            && again.settings.face == profile::Face::Round
            && again.settings.time_format == profile::TimeFormat::Twelve,
        "reopened profile did not preserve the checked state",
    )?;
    // Switch to the old document and open a named local container. The visible address and title
    // are identical but Ctrl+Tab still returns to the original independent tab.
    click(&u, 27., 78.);
    let original = a.borrow().browser.active().id;
    let original_count = a.borrow().browser.tabs.len();
    click(&u, 967., 28.);
    expect(
        u.get_panel().as_str() == "containers",
        "address context chip did not open",
    )?;
    // The text box starts 45px below the menu top. Contents determine its actual bounded height.
    let menu_top = 720. - (66. + 2. * 36. + 55. + 41.) - 10.;
    click(&u, 103., menu_top + 62.);
    for c in "Music".chars() {
        key(&u, c.to_string().into());
    }
    key(&u, Key::Return.into());
    expect(
        a.borrow().browser.tabs.len() == original_count + 1
            && u.get_container_title().as_str() == "Music"
            && a.borrow().browser.active().id != original,
        "new named context did not create an independent tab",
    )?;
    chord(&u, Key::Control, "l");
    for c in "workbench/index.html".chars() {
        key(&u, c.to_string().into());
    }
    key(&u, Key::Return.into());
    expect(
        u.get_address().contains("workbench/index.html"),
        "address did not open bundled engine workbench",
    )?;
    scene(&off, &u, &a, out, "workbench.png")?;
    // The workspace name lives in a real field, not native test-only commands.
    click(&u, 26., 28.);
    expect(
        u.get_panel().as_str() == "workspaces",
        "workspace switcher did not open",
    )?;
    let ws_top = 720. - (66. + 36. + 41.) - 10.;
    click(&u, 105., ws_top + 60.);
    for c in "Studio".chars() {
        key(&u, c.to_string().into());
    }
    key(&u, Key::Return.into());
    expect(
        u.get_workspace_title().as_str() == "Studio"
            && u.get_tabs().row_count() == 1
            && u.get_is_new(),
        "named workspace did not show an independent new tab",
    )?;
    click(&u, 26., 28.);
    let ws_top = 720. - (66. + 2. * 36. + 41.) - 10.;
    click(&u, 105., ws_top + 47. + 38. + 17.);
    expect(
        u.get_workspace_title().as_str() == "Personal"
            && u.get_container_title().as_str() == "Music"
            && u.get_address().contains("workbench/index.html"),
        "switching workspace did not restore the exact tab/identity",
    )?;
    click(&u, 28., 698.);
    u.window().set_size(LogicalSize::new(390., 520.));
    scene(&off, &u, &a, out, "narrow.png")?;
    expect(u.get_compact(), "narrow width did not compact the sidebar")?;
    println!("PASS: ordinary Slint UI: address focus while photo loads, fixture navigation/back/Ctrl+T, settings through the footer, real variable width, 12h format, photo reset, Classic, restart and 390px reflow. Off-screen renderer; not a native OS window.");
    Ok(())
}
