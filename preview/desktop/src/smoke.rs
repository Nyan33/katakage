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
#[cfg(feature = "https-lab")]
pub(crate) mod https_bench;
#[cfg(feature = "https-lab")]
pub(crate) mod https_lab;
pub(crate) mod offline_game_check;
pub(crate) mod window_chrome;
struct Offscreen(Rc<MinimalSoftwareWindow>);
thread_local! { static TEST_CLIP:RefCell<Option<String>>=const{RefCell::new(None)}; }
impl Platform for Offscreen {
    fn set_clipboard_text(&self, text: &str, which: slint::platform::Clipboard) {
        if matches!(which, slint::platform::Clipboard::DefaultClipboard) {
            TEST_CLIP.with(|c| *c.borrow_mut() = Some(text.to_owned()));
        }
    }
    fn clipboard_text(&self, which: slint::platform::Clipboard) -> Option<String> {
        match which {
            slint::platform::Clipboard::DefaultClipboard => TEST_CLIP.with(|c| c.borrow().clone()),
            _ => None,
        }
    }

    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}
pub(super) fn key(ui: &ShellWindow, k: SharedString) {
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: k.clone() });
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: k });
}
pub(super) fn chord(ui: &ShellWindow, modifier: Key, k: &str) {
    let m: SharedString = modifier.into();
    ui.window()
        .dispatch_event(WindowEvent::KeyPressed { text: m.clone() });
    key(ui, k.into());
    ui.window()
        .dispatch_event(WindowEvent::KeyReleased { text: m });
}
pub(super) fn click(ui: &ShellWindow, x: f32, y: f32) {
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
fn context_click(ui: &ShellWindow, x: f32, y: f32) {
    let pos = LogicalPosition::new(x, y);
    ui.window()
        .dispatch_event(WindowEvent::PointerMoved { position: pos });
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position: pos,
        button: PointerEventButton::Right,
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position: pos,
        button: PointerEventButton::Right,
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
    card(268., 326.);
    expect(
        a.borrow().settings.face == profile::Face::Round && u.get_has_width() && u.get_has_weight(),
        "clicking Round did not expose actual variable axes",
    )?;
    let old = a.borrow().settings.width;
    card(585., 513.);
    expect(
        a.borrow().settings.width != old,
        "clicking the width slider did not change the font",
    )?;
    card(587., 604.);
    card(587., 534.);
    expect(
        a.borrow().settings.time_format == profile::TimeFormat::Twelve,
        "12-hour format control did not work",
    )?;
    scene(&off, &u, &a, out, "appearance.png")?;
    card(624., 194.);
    expect(
        !u.get_custom_photo()
            && sample.is_file()
            && !session.path().join("profile/wallpaper.jpg").exists(),
        "Reset did not remove only the app's local copy",
    )?;
    scene(&off, &u, &a, out, "clock-settings.png")?;
    card(487., 89.);
    expect(u.get_classic(), "Classic layout control did not switch")?;
    card(662., 28.);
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
    click(&u, 997., 28.);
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

/// Sample time and local fixture titles are explicit deterministic QA data; all screenshots use
/// the real shell, never a bitmap mockup. Nothing opens the Internet or touches a user's profile.
pub fn visual(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let p = Profile(scratch.path().join("profile"));
    let seed = p.built_in()?;
    let app = Rc::new(RefCell::new(App::new(&u, &seed, false)?));
    app.borrow_mut().bind_profile(p, false);
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(1440., 900.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    {
        let mut a = app.borrow_mut();
        a.art.audit_time = Some((23, 42));
        a.settings.time_format = profile::TimeFormat::TwentyFour;
        a.browser.new_workspace("Studio")?;
        for (i, page) in [
            "index.html",
            "study.html",
            "workbench/index.html",
            "workbench/gallery.html",
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                a.browser.new_tab(0)?;
            }
            if i == 0 {
                let id = a.browser.active().id;
                a.browser.toggle_pin(id)?;
            }
            let v = a.browser.go(page, false)?;
            a.reset_view(v);
            a.browser.bookmark();
            if i < 2 {
                let id = a.browser.active().id;
                a.browser.toggle_pin(id)?;
            }
        }
        a.browser.new_tab(0)?;
        a.reset_view(None);
        a.classic = true;
        a.compact = false;
        a.sync_views(true);
    }
    scene(&off, &u, &app, out, "01-classic-1440.png")?;
    // Gear is the same user-facing entry as the lower sidebar's New tab settings.
    click(&u, 1400., 858.);
    expect(
        u.get_panel().as_str() == "settings",
        "Classic gear did not open settings",
    )?;
    let card = |x: f32, y: f32| click(&u, u.get_settings_left() + x, u.get_settings_top() + y);
    card(600., 89.);
    card(662., 28.);
    app.borrow_mut().handle("rail");
    u.invoke_focus_address();
    expect(
        u.get_address_focused(),
        "Minimal did not accept direct address input",
    )?;
    scene(&off, &u, &app, out, "02-minimal-1440.png")?;
    audit_pin(&off, &u, &app, out, "100")?;
    app.borrow_mut().handle("settings");
    card(267., 325.);
    card(249., 513.);
    card(584., 513.);
    card(588., 604.);
    card(581., 500.); // open time format and choose System at the top
    expect(
        u.get_has_weight()
            && u.get_has_width()
            && app.borrow().settings.face == profile::Face::Round,
        "font controls not in their approved location",
    )?;
    scene(&off, &u, &app, out, "03-settings-1440.png")?;
    // Visible "Choose photo…" and Reset stay above all font tiles under both layout selections.
    let sample = scratch.path().join("Limestone-test.png");
    let photo = image::RgbImage::from_fn(160, 105, |x, y| {
        let v = if x + y < 178 { 199u8 } else { 218u8 };
        image::Rgb([v, v - 5, v - 8])
    });
    photo.save(&sample).map_err(|e| e.to_string())?;
    newtab::load_photo(&app, sample.clone(), false);
    let deadline = std::time::Instant::now() + Duration::from_secs(8);
    while !u.get_custom_photo() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        slint::platform::update_timers_and_animations();
    }
    expect(u.get_custom_photo(), "visual-test wallpaper did not load")?;
    card(103., 416.); // row 2 column 1: Poster
    card(422., 416.); // row 2 column 3: Pixel
    expect(
        app.borrow().settings.face == profile::Face::Pixel,
        "approved second font row was not clickable",
    )?;
    scene(&off, &u, &app, out, "05-local-photo-1440.png")?;
    card(480., 89.);
    expect(u.get_classic(), "Classic mode selection disappeared")?;
    card(624., 194.);
    expect(
        !u.get_custom_photo() && sample.is_file(),
        "Wallpaper reset must be above clock fonts even in Classic",
    )?;
    card(600., 89.);
    u.window().set_size(LogicalSize::new(390., 520.));
    scene(&off, &u, &app, out, "06-settings-390.png")?;
    expect(u.get_compact(), "narrow audit lost square rail")?;
    // The title stays fixed and the actual Flickable receives ordinary wheel input. The
    // Time format dropdown, last of the four sections, must remain usable on a small window.
    u.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(197., 378.),
        delta_x: 0.,
        delta_y: -780.,
    });
    slint::platform::update_timers_and_animations();
    scene(&off, &u, &app, out, "07-settings-390-scrolled.png")?;
    // At the lower bound the last menu occupies the trailing 78 px of its scroll content.
    let panel_bottom = u.get_settings_top() + 488.;
    click(&u, 285., panel_bottom - 66.);
    click(&u, 285., panel_bottom - 141.);
    expect(
        app.borrow().settings.time_format == profile::TimeFormat::Twelve,
        "narrow settings wheel did not expose a working time-format menu",
    )?;
    // Unlike the new-tab capture, this frame shows the normal enabled Reload/Bookmark and
    // the application's chrome around text painted by the independent document engine.
    app.borrow_mut().handle("dismiss");
    u.window().set_size(LogicalSize::new(1440., 900.));
    let article = {
        let a = app.borrow();
        a.browser
            .tabs
            .iter()
            .find(|t| {
                t.workspace == a.browser.workspace
                    && t.place()
                        .path()
                        .is_some_and(|p| p.ends_with("workbench/index.html"))
            })
            .map(|t| t.id)
            .ok_or("article tab missing")?
    };
    {
        let mut a = app.borrow_mut();
        a.compact = false;
        a.action(&format!("tab:{article}"))?;
        a.sync_views(true);
    }
    scene(&off, &u, &app, out, "08-wide-article.png")?;
    expect(
        !u.get_is_new() && u.get_tabs().row_count() >= 4,
        "article visual audit did not exercise the real tab shelf",
    )?;
    {
        let mut a = app.borrow_mut();
        a.compact = true;
        a.sync_views(false);
    }
    scene(&off, &u, &app, out, "09-compact-article.png")?;
    u.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
    u.window().set_size(LogicalSize::new(1440., 900.));
    scene(&off, &u, &app, out, "10-compact-article-125.png")?;
    let raster = image::image_dimensions(out.join("10-compact-article-125.png"))
        .map_err(|e| e.to_string())?;
    expect(
        raster == (1800, 1125),
        "compact 125% audit was not a genuine device render",
    )?;
    audit_pin(&off, &u, &app, out, "125")?;

    println!("PASS visual audit: desktop 1440×900 + 390×520 actual rendered frames; Classic/Minimal, centered settings, first two sections and real wallpaper Reset above the font tiles in either layout. Fixed QA time 23:42, fixture titles local; not screenshots of an interactive OS.");
    Ok(())
}

/// Pin toggling may reorder rows. Filter to exactly the same tab before
/// capturing, assert its real ID in both states, and measure only its badge.
fn audit_pin(
    off: &Rc<MinimalSoftwareWindow>,
    u: &ShellWindow,
    app: &Rc<RefCell<App>>,
    out: &Path,
    suffix: &str,
) -> Result<(), String> {
    let (id, saved_query) = {
        let mut a = app.borrow_mut();
        let tab = a
            .browser
            .tabs
            .iter()
            .find(|t| t.workspace == a.browser.workspace && t.pinned)
            .ok_or("missing pinned fixture tab")?;
        let (id, title) = (tab.id, tab.title.clone());
        let saved_query = std::mem::replace(&mut a.query, title);
        a.sync_views(false);
        (id, saved_query)
    };
    let one_tile = |pinned| {
        let tabs = u.get_tabs();
        tabs.row_count() == 1
            && tabs
                .row_data(0)
                .is_some_and(|t| t.id as u64 == id && t.pinned == pinned)
            && u.get_collapsed()
    };
    let with = format!("pin-{suffix}-with.png");
    let without = format!("pin-{suffix}-without.png");
    expect(
        one_tile(true),
        "pin proof must start with the one intended tab",
    )?;
    scene(off, u, app, out, &with)?;
    {
        let mut a = app.borrow_mut();
        a.browser.toggle_pin(id)?;
        a.sync_views(false);
    }
    expect(
        one_tile(false),
        "pin proof reordering swapped to another tab",
    )?;
    scene(off, u, app, out, &without)?;
    {
        let mut a = app.borrow_mut();
        a.browser.toggle_pin(id)?;
        a.query = saved_query;
        a.sync_views(false);
    }
    let a = image::open(out.join(with))
        .map_err(|e| e.to_string())?
        .to_rgb8();
    let b = image::open(out.join(without))
        .map_err(|e| e.to_string())?
        .to_rgb8();
    let px = |logical| (logical as f32 * u.window().scale_factor()).round() as u32;
    let (x0, x1, y0, y1) = (px(32), px(47), px(62), px(77));
    let delta = (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| a.get_pixel(x, y)[0].abs_diff(b.get_pixel(x, y)[0]) > 24)
        .count();
    // Check an unaffected patch behind the monogram as well as the stable ID.
    let content_unchanged = (px(77)..px(94))
        .flat_map(|y| (px(16)..px(32)).map(move |x| (x, y)))
        .all(|(x, y)| a.get_pixel(x, y) == b.get_pixel(x, y));
    expect(
        content_unchanged && delta >= 4,
        "same compact tab did not retain its inner tile while the original pin changed",
    )?;
    println!("[visual {suffix}%] same tab ID, {delta} changed badge pixels and unchanged monogram");
    Ok(())
}

/// Drive the ordinary shell handlers on private disposable files so disappearing and restored
/// pages can be tested without modifying either the user's documents or repo fixtures.
pub fn document(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("notes.html");
    let other = tmp.path().join("second.html");
    fs::write(
        tmp.path().join("notebook.svg"),
        include_bytes!("../../../fixtures/workbench/bench-icon.svg"),
    )
    .map_err(|e| e.to_string())?;
    fs::write(&seed, "<html><head><title>Workshop notebook</title><link rel='icon' href='notebook.svg'></head><body style='background:#ece8e2;color:#29272b'><main><h1>Stone bench</h1><p>First line of the notebook. Café · がくせい.</p><div style='width:134px'><a href='second.html'>A long link that wraps over several lines</a></div><p><a href='second.html'>Second route to the same file</a></p><p style='margin-top:1100px'>The stone bench is cold.</p></main></body></html>").map_err(|e|e.to_string())?;
    fs::write(
        &other,
        "<title>Second note</title><h1>Second note</h1><p>No search matches in this file.</p>",
    )
    .map_err(|e| e.to_string())?;
    let p = Profile(tmp.path().join("profile"));
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    app.borrow_mut().bind_profile(p.clone(), false);
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(940., 650.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    scene(&off, &u, &app, out, "01-notebook.png")?;
    let original = app.borrow().browser.active().id;
    expect(
        u.get_tabs()
            .row_data(0)
            .is_some_and(|t| t.icon.size().width == 48),
        "explicit local page icon did not reach sidebar",
    )?;
    chord(&u, Key::Control, "d");
    expect(
        u.get_favorites()
            .row_data(0)
            .is_some_and(|t| t.icon.size().width == 48),
        "bookmark did not reuse page's actual icon",
    )?;
    click(&u, 450., 325.);
    key(&u, Key::Tab.into());
    let first = app
        .borrow()
        .page_focus
        .id
        .ok_or("Tab did not enter first document anchor")?;
    key(&u, Key::Tab.into());
    let second_link = app
        .borrow()
        .page_focus
        .id
        .ok_or("Tab did not reach second document anchor")?;
    expect(
        first != second_link,
        "identical destinations merged two genuine anchors",
    )?;
    chord(&u, Key::Shift, slint::SharedString::from(Key::Tab).as_str());
    expect(
        app.borrow().page_focus.id == Some(first),
        "Shift+Tab did not return to first anchor",
    )?;
    scene(&off, &u, &app, out, "06-keyboard-link.png")?;
    key(&u, Key::Return.into());
    expect(
        u.get_window_title().contains("Second note"),
        "keyboard Enter did not navigate through own engine",
    )?;
    expect(
        u.get_tabs()
            .row_data(0)
            .is_some_and(|t| t.icon.size().width == 0),
        "page without an explicit icon reused the previous page's icon",
    )?;
    chord(
        &u,
        Key::Alt,
        slint::SharedString::from(Key::LeftArrow).as_str(),
    );
    expect(
        u.get_window_title().contains("Workshop notebook"),
        "back shortcut did not restore original document",
    )?;
    chord(&u, Key::Control, "f");
    for c in "stone bench".chars() {
        key(&u, c.to_string().into());
    }
    expect(
        u.get_find_count().as_str() == "1 / 2",
        "Ctrl+F did not focus Find in page or count the real text",
    )?;
    key(&u, Key::Return.into());
    expect(
        u.get_find_count().as_str() == "2 / 2" && app.borrow().browser.active().scroll > 200,
        "Enter did not reveal second hit beyond the viewport",
    )?;
    scene(&off, &u, &app, out, "02-find-second.png")?;
    // Check the mouse-accessible previous button, not only the search state machine.
    click(&u, 846., 94.);
    expect(
        u.get_find_count().as_str() == "1 / 2" && app.borrow().browser.active().scroll == 0,
        "Previous match control did not return to first match",
    )?;
    key(&u, Key::Escape.into());
    expect(!u.get_finding(), "Escape did not leave page find")?;
    // Type decomposed accents through the ordinary Find field and leave the source text untouched.
    for query in ["cafe\u{301}", "か\u{3099}"] {
        chord(&u, Key::Control, "f");
        chord(&u, Key::Control, "a");
        key(&u, query.into());
        expect(
            u.get_find_count().as_str() == "1 / 1",
            "Canonical spelling did not identify one real visible grapheme sequence",
        )?;
        key(&u, Key::Escape.into());
    }
    chord(&u, Key::Control, "t");
    for c in "second.html".chars() {
        key(&u, c.to_string().into());
    }
    key(&u, Key::Return.into());
    expect(
        u.get_window_title().contains("Second note"),
        "second fixture address did not navigate",
    )?;
    let second = app.borrow().browser.active().id;
    // Remove only the test-owned file while the second document is active.
    let moved = tmp.path().join("notes-temporarily-away.html");
    fs::rename(&seed, &moved).map_err(|e| e.to_string())?;
    // Ctrl+Tab on native text controls is handled by the shell, not a dock focus move.
    chord(
        &u,
        Key::Control,
        slint::SharedString::from(Key::Tab).as_str(),
    );
    expect(
        app.borrow().browser.active().id == original
            && u.get_missing_file()
            && u.get_address().contains("notes.html"),
        "missing file did not preserve original tab or retained previous document pixels",
    )?;
    scene(&off, &u, &app, out, "03-file-unavailable.png")?;
    fs::rename(&moved, &seed).map_err(|e| e.to_string())?;
    key(&u, Key::F5.into());
    expect(
        !u.get_missing_file()
            && app.borrow().browser.active().id == original
            && u.get_window_title().contains("Workshop notebook"),
        "restored local file did not reload into original tab",
    )?;
    context_click(&u, 27., 120.);
    expect(
        u.get_panel().as_str() == "tab-actions" && app.borrow().browser.active().id == original,
        "secondary tab click changed active page or did not open actions",
    )?;
    click(&u, 113., u.get_tab_menu_y() + 63.);
    expect(
        u.get_tab_group_gap()
            && u.get_tabs()
                .row_data(0)
                .is_some_and(|t| t.id == second as i32 && t.pinned)
            && app.borrow().browser.active().id == original,
        "Pin must group the background tab without switching",
    )?;
    scene(&off, &u, &app, out, "05-pinned-background.png")?;
    chord(
        &u,
        Key::Control,
        slint::SharedString::from(Key::Tab).as_str(),
    );
    expect(
        app.borrow().browser.active().id == second,
        "recovery discarded other document",
    )?;
    chord(&u, Key::Shift, slint::SharedString::from(Key::F10).as_str());
    expect(
        u.get_panel().as_str() == "tab-actions"
            && u.get_menu_items()
                .row_data(0)
                .is_some_and(|m| m.title.as_str() == "Unpin tab"),
        "keyboard context menu did not reflect the pinned tab",
    )?;
    key(&u, Key::Escape.into());
    chord(&u, Key::Control, "f");
    for c in "nonexistent".chars() {
        key(&u, c.to_string().into());
    }
    expect(
        u.get_find_count().as_str() == "No matches",
        "a search result leaked across documents",
    )?;
    u.window().set_size(LogicalSize::new(390., 520.));
    scene(&off, &u, &app, out, "04-find-narrow.png")?;
    expect(
        !fs::read_to_string(p.0.join("shell-v1.json"))
            .map_err(|e| e.to_string())?
            .contains("nonexistent"),
        "transient query was stored in profile",
    )?;
    println!("PASS document shell: Ctrl+F on a real fixture, two exact hits, ordinary Enter/previous/Escape, scroll to selection and back; two tabs, missing-file fallback, restore/F5, unchanged identity and private search state. Offscreen.");
    Ok(())
}

/// Change the actual platform scale event without changing the layout size. The desktop input
/// pipeline stays in logical coordinates, while the article, corners and clock acquire new pixels.
pub fn dpi(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("notes.html");
    fs::write(&seed,"<title>Quiet notebook</title><style>body{background:#ece8e2;color:#29272b} @media (orientation:portrait){body{background:#e7d6ee}}</style><body><h1>Quiet notebook</h1><p>A study in graphite and ink.</p><p><a href='other.html'>Use this link</a></p><p><picture><source media='(orientation:portrait)' srcset='portrait.ppm'><img width='30' src='normal.ppm' srcset='dense.ppm 2x' alt='Ink swatch'></picture></p>").map_err(|e|e.to_string())?;
    fs::write(
        tmp.path().join("other.html"),
        "<title>Other note</title><h1>Other note</h1>",
    )
    .map_err(|e| e.to_string())?;
    for (name, width, ink) in [
        ("normal.ppm", 2, "200 40 60 "),
        ("dense.ppm", 4, "20 130 90 "),
        ("portrait.ppm", 6, "90 75 180 "),
    ] {
        let height = width / 2;
        fs::write(
            tmp.path().join(name),
            format!("P3\n{width} {height}\n255\n{}", ink.repeat(width * height)),
        )
        .map_err(|e| e.to_string())?;
    }
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(760., 520.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    let mut origin = None;
    let mut logical_page = None;
    for (tag, scale) in [("100", 1.0f32), ("125", 1.25), ("150", 1.5)] {
        u.window().dispatch_event(WindowEvent::ScaleFactorChanged {
            scale_factor: scale,
        });
        u.window().set_size(LogicalSize::new(760., 520.));
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(20));
        slint::platform::update_timers_and_animations();
        scene(&off, &u, &app, out, &format!("document-{tag}.png"))?;
        let painted = {
            let a = app.borrow();
            let sc = a.scene.as_ref().ok_or("No article after changing DPI")?;
            let (r, img) = sc
                .ops()
                .iter()
                .find_map(|op| match op {
                    katakage::layout::Op::Image(r, img) => Some((r, img)),
                    _ => None,
                })
                .ok_or("Missing source image after changing DPI")?;
            let (expected, ink) = if scale == 1. {
                (2, [200u8, 40, 60])
            } else {
                (4, [20u8, 130, 90])
            };
            let px = ((r.x + 3) as f32 * scale).floor() as usize;
            let py = ((r.y + 3 - a.browser.active().scroll) as f32 * scale).floor() as usize;
            let rgb = u
                .get_page_image()
                .to_rgb8()
                .ok_or("No displayed image for source check")?;
            let at = (py * rgb.width() as usize + px) * 3;
            img.width == expected
                && r.w == 30
                && r.h == 15
                && rgb.as_bytes().get(at..at + 3) == Some(ink.as_slice())
        };
        expect(painted,"DPI change did not reselect and actually paint the local image while preserving its CSS size")?;
        let (w, h) = app.borrow().size;
        let sz = u.get_page_image().size();
        expect(
            (u.get_device_ratio() - scale).abs() < 0.01,
            "toolkit physical ratio not updated",
        )?;
        expect(
            sz.width == (w as f32 * scale).round() as u32
                && sz.height == (h as f32 * scale).round() as u32,
            "document has stale physical pixels",
        )?;
        expect(
            u.get_corner_masks().row_data(0).unwrap().size().width == (12. * scale).round() as u32,
            "matte has stale device scale",
        )?;
        expect(
            *logical_page.get_or_insert((w, h)) == (w, h),
            "logical document changed with DPI",
        )?;
        let r = app.borrow().scene.as_ref().unwrap().keyboard_links()[0].rects[0];
        let xy = (r.x + r.w / 2, r.y + r.h / 2);
        expect(
            *origin.get_or_insert(xy) == xy,
            "same rendered link changed its logical hit point",
        )?;
        click(&u, 400., 300.);
        key(&u, Key::Tab.into());
        expect(
            app.borrow().page_focus.id.is_some(),
            "Tab did not enter the link after scale change",
        )?;
        scene(&off, &u, &app, out, &format!("focus-{tag}.png"))?;
        // Obtain the page position from its logical chrome offsets instead of guessing physical pixels.
        click(
            &u,
            u.get_page_origin_x() + xy.0 as f32,
            u.get_page_origin_y() + xy.1 as f32,
        );
        expect(
            app.borrow().browser.active().title == "Other note",
            "same logical point did not navigate",
        )?;
        app.borrow_mut().action("back")?;
        app.borrow_mut().nav(model::NEW, false);
        app.borrow_mut().art.audit_time = Some((23, 42));
        app.borrow_mut().new_tab_art();
        let cr = u.get_clock_image().size();
        expect(
            (cr.width as f32 - u.get_clock_width() * scale).abs() < 2.,
            "clock resolution mismatch",
        )?;
        scene(&off, &u, &app, out, &format!("minimal-{tag}.png"))?;
        app.borrow_mut().nav("notes.html", false);
        println!(
            "{tag}% logical article {w}x{h}; physical {}x{}; stable logical link ({},{})",
            sz.width, sz.height, xy.0, xy.1
        );
    }
    // Change only height. The same document remains mounted while both source
    // art and the CSS canvas independently reevaluate in the real shell.
    u.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
    for (h, portrait) in [(520., false), (970., true), (520., false)] {
        u.window().set_size(LogicalSize::new(760., h));
        slint::platform::update_timers_and_animations();
        std::thread::sleep(Duration::from_millis(25));
        slint::platform::update_timers_and_animations();
        scene(
            &off,
            &u,
            &app,
            out,
            if portrait {
                "portrait-window.png"
            } else {
                "landscape-window.png"
            },
        )?;
        let a = app.borrow();
        let sc = a
            .scene
            .as_ref()
            .ok_or("Missing document on orientation change")?;
        let (r, img) = sc
            .ops()
            .iter()
            .find_map(|op| match op {
                katakage::layout::Op::Image(r, img) => Some((r, img)),
                _ => None,
            })
            .ok_or("Missing drawn picture on orientation change")?;
        let rendered = u
            .get_page_image()
            .to_rgb8()
            .ok_or("No physical page pixels")?;
        let samp = |x: usize, y: usize| {
            let off = (y * rendered.width() as usize + x) * 3;
            &rendered.as_bytes()[off..off + 3]
        };
        let (source, ink, canvas) = if portrait {
            (6, &[90, 75, 180][..], &[231, 214, 238][..])
        } else {
            (2, &[200, 40, 60][..], &[236, 232, 226][..])
        };
        expect(
            (a.size.0 <= a.size.1) == portrait
                && img.width == source
                && samp((r.x + 3) as usize, (r.y + 3) as usize) == ink
                && samp(10, (a.size.1 - 20) as usize) == canvas,
            "Actual browser resize did not update both the picture and document background",
        )?;
    }
    println!("PASS fractional DPI: platform scale events, physical article and matte, same logical pointer link, keyboard focus and real variable-clock render. Software display, not monitor hotplug.");
    Ok(())
}

/// The only clipboard here is a process-local memory cell, supplied by the test platform through
/// exactly the same API the native Winit backend uses. Never touches the caller's clipboard.
pub fn selection(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("notes.html");
    fs::write(&seed,"<title>Notebook</title><body style='background:#ece8e2;color:#29272b'><h1>Notebook</h1><p style='width:120px'><a href='other.html'>Graphite and raspberry</a></p><p>Quiet morning</p><p>日本語</p><div hidden>Hidden metadata</div><p style='margin-top:630px'>Last line</p>").map_err(|e|e.to_string())?;
    fs::write(
        tmp.path().join("other.html"),
        "<title>Other note</title><p>Another file.</p>",
    )
    .map_err(|e| e.to_string())?;
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(820., 580.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    scene(&off, &u, &app, out, "01-initial.png")?;
    let endpoints = |phrase: &str| -> Result<(LogicalPosition, LogicalPosition), String> {
        let a = app.borrow();
        let scene = a.scene.as_ref().unwrap();
        let found = scene.find(phrase, 2);
        let bs = &found
            .first()
            .ok_or_else(|| format!("couldn't find {phrase}"))?
            .bounds;
        let l = bs.first().unwrap();
        let r = bs.last().unwrap();
        let y = |r: &katakage::layout::Rect| {
            u.get_page_origin_y() + (r.y + r.h / 2 - a.browser.active().scroll) as f32
        };
        Ok((
            LogicalPosition::new(u.get_page_origin_x() + l.x as f32, y(l)),
            LogicalPosition::new(u.get_page_origin_x() + (r.x + r.w - 1) as f32, y(r)),
        ))
    };
    let drag = |from: LogicalPosition, to: LogicalPosition| {
        u.window()
            .dispatch_event(WindowEvent::PointerMoved { position: from });
        u.window().dispatch_event(WindowEvent::PointerPressed {
            position: from,
            button: PointerEventButton::Left,
        });
        u.window()
            .dispatch_event(WindowEvent::PointerMoved { position: to });
        u.window().dispatch_event(WindowEvent::PointerReleased {
            position: to,
            button: PointerEventButton::Left,
        });
    };
    let clip = || TEST_CLIP.with(|c| c.borrow().clone());
    let (ws, we) = endpoints("morning")?;
    let wx = (ws.x + we.x) / 2.;
    click(&u, wx, ws.y);
    click(&u, wx, ws.y);
    expect(
        u.invoke_selection_text().as_str() == "morning" && clip().is_none(),
        "Double-click on the ordinary page did not select only the word without copying",
    )?;
    key(&u, Key::Escape.into());
    let (a, b) = endpoints("Graphite and raspberry")?;
    drag(a, b);
    expect(
        app.borrow().browser.active().title == "Notebook",
        "drag on an anchor unexpectedly followed its href",
    )?;
    expect(
        u.invoke_selection_text().as_str() == "Graphite and raspberry",
        "wrapped link text did not select exactly",
    )?;
    expect(
        clip().is_none(),
        "simple selection overwrote the default clipboard",
    )?;
    chord(&u, Key::Control, "c");
    expect(
        clip().as_deref() == Some("Graphite and raspberry"),
        "explicit Ctrl+C did not copy through desktop clipboard API",
    )?;
    scene(&off, &u, &app, out, "02-wrapped-selection.png")?;
    let (c, _) = endpoints("Quiet morning")?;
    let (_, d) = endpoints("日本語")?;
    drag(d, c);
    expect(
        u.invoke_selection_text().as_str() == "Quiet morning\n日本語",
        "reverse multilingual paragraph selection mismatch",
    )?;
    chord(&u, Key::Control, "c");
    expect(
        clip().as_deref() == Some("Quiet morning\n日本語"),
        "multiline Unicode clipboard was flattened",
    )?;
    key(&u, Key::Escape.into());
    expect(
        u.invoke_selection_text().is_empty(),
        "Escape did not clear document selection",
    )?;
    let before = clip();
    chord(&u, Key::Control, "a");
    let full = "Notebook\nGraphite and raspberry\nQuiet morning\n日本語\nLast line";
    expect(
        u.invoke_selection_text().as_str() == full,
        "Ctrl+A did not select the document in reading order, including below the viewport",
    )?;
    expect(
        clip() == before,
        "Select All touched the clipboard without copying",
    )?;
    chord(&u, Key::Control, "c");
    expect(
        clip().as_deref() == Some(full),
        "Explicit Copy did not copy the full document",
    )?;
    key(&u, Key::Escape.into());
    drag(a, b);
    chord(&u, Key::Control, "l");
    chord(&u, Key::Control, "a");
    key(&u, "x".into());
    expect(
        u.get_address().as_str() == "x" && u.invoke_selection_text().as_str() != full,
        "Address select-all lost the draft or took document focus",
    )?;
    chord(&u, Key::Control, "c");
    expect(
        clip().as_deref() != Some("Graphite and raspberry"),
        "address focus hijacked Ctrl+C and copied the article",
    )?;
    let pt = LogicalPosition::new(a.x + 2., a.y);
    click(&u, pt.x, pt.y);
    expect(
        app.borrow().browser.active().title == "Other note" && u.invoke_selection_text().is_empty(),
        "simple click/clear across navigation failed",
    )?;
    println!("PASS document selection: forward wrap, reverse CJK + newline, drag over link vs click, Select All across the complete visible document, explicit Ctrl+C through memory test clipboard, Escape and separate address focus; no OS clipboard access.");
    Ok(())
}

/// Drive script-free summaries like real document controls. Opening a group must not navigate
/// the browser, and a real link embedded in a summary must still take precedence.
pub fn disclosure(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let p = Profile(tmp.path().join("profile"));
    let seed = p
        .built_in()?
        .parent()
        .unwrap()
        .join("workbench/disclosure.html");
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(920., 690.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    scene(&off, &u, &app, out, "01-closed.png")?;
    let (tab, address) = (app.borrow().browser.active().id, u.get_address());
    let control = |label: &str| -> Result<(bool, LogicalPosition), String> {
        let a = app.borrow();
        let sc = a.scene.as_ref().unwrap();
        let d = sc
            .disclosures()
            .iter()
            .find(|d| d.label == label)
            .ok_or_else(|| format!("no visible summary: {label}"))?;
        let r = d.rect;
        Ok((
            d.open,
            LogicalPosition::new(
                u.get_page_origin_x() + (r.x + r.w / 2) as f32,
                u.get_page_origin_y() + (r.y + r.h / 2 - a.browser.active().scroll) as f32,
            ),
        ))
    };
    let outer = "First field observation";
    let nested = "Material notes";
    expect(
        !control(outer)?.0 && control(nested).is_err(),
        "nested summary visible before parent opened",
    )?;
    // Focus the document (on an inert margin) and traverse through the exact native reachable nodes.
    click(&u, 85., 85.);
    key(&u, Key::Tab.into());
    key(&u, Key::Return.into());
    expect(
        control(outer)?.0 && !control(nested)?.0,
        "primary summary did not open by keyboard",
    )?;
    key(&u, Key::Tab.into());
    key(&u, " ".into());
    expect(
        control(nested)?.0,
        "Space did not open focused nested summary",
    )?;
    expect(
        app.borrow()
            .scene
            .as_ref()
            .unwrap()
            .find("brushed metal", 1)
            .len()
            == 1,
        "expanded content absent from find index",
    )?;
    scene(&off, &u, &app, out, "02-open-nested.png")?;
    let (_, pt) = control(outer)?;
    click(&u, pt.x, pt.y);
    expect(
        !control(outer)?.0 && control(nested).is_err(),
        "pointer failed to collapse visible subtree",
    )?;
    expect(
        app.borrow()
            .scene
            .as_ref()
            .unwrap()
            .find("brushed metal", 1)
            .is_empty(),
        "collapsed article text remained searchable",
    )?;
    expect(
        app.borrow().browser.active().id == tab && u.get_address() == address,
        "disclosure produced spurious navigation",
    )?;
    let (_, pt) = control(outer)?;
    click(&u, pt.x, pt.y);
    expect(
        control(nested)?.0,
        "nested open state lost when parent reopened inside same document",
    )?;
    key(&u, " ".into());
    expect(
        !control(outer)?.0 && control(nested).is_err(),
        "pointer-selected parent did not become the keyboard target",
    )?;
    let (_, pt) = control(outer)?;
    click(&u, pt.x, pt.y);
    // Duplicate the same local filename into a second container/tab: runtime state may not leak.
    app.borrow_mut().action("add-container:Reading")?;
    expect(
        app.borrow().browser.active().id != tab && !control(outer)?.0,
        "open summary leaked into a different tab/container",
    )?;
    chord(
        &u,
        Key::Control,
        slint::SharedString::from(Key::Tab).as_str(),
    );
    expect(
        app.borrow().browser.active().id == tab && control(outer)?.0 && control(nested)?.0,
        "switching back lost exact tab's nested disclosure state",
    )?;
    key(&u, Key::F5.into());
    expect(!control(outer)?.0, "Reload restored stale disclosure state")?;
    let (_, pt) = control(outer)?;
    click(&u, pt.x, pt.y);
    chord(
        &u,
        Key::Control,
        slint::SharedString::from(Key::Tab).as_str(),
    );
    let mut rewritten = fs::read_to_string(&seed).map_err(|e| e.to_string())?;
    rewritten.push_str("<!-- source revision -->");
    fs::write(&seed, rewritten).map_err(|e| e.to_string())?;
    chord(
        &u,
        Key::Control,
        slint::SharedString::from(Key::Tab).as_str(),
    );
    expect(
        !control(outer)?.0,
        "source-edited file restored old DOM state",
    )?;
    let opt = seed.parent().unwrap().join("viewport.html");
    fs::write(&opt,"<title>Viewport</title><style>body{margin:0} .spacer{height:20vh} @media(max-height:400px){.spacer{height:28px}}</style><div class='spacer'></div><p>Height witness</p>").map_err(|e|e.to_string())?;
    app.borrow_mut().nav("viewport.html", false);
    let at = || -> i32 {
        app.borrow()
            .scene
            .as_ref()
            .unwrap()
            .find("Height witness", 1)[0]
            .bounds[0]
            .y
    };
    let y1 = at();
    let vh = app.borrow().size.1;
    u.window().set_size(LogicalSize::new(920., 410.));
    scene(&off, &u, &app, out, "03-compact-viewport.png")?;
    let y2 = at();
    expect(
        ((y1 - (vh as f32 * 0.2).round() as i32) - (y2 - 28)).abs() <= 2,
        "height-only native resize did not switch the CSS media query",
    )?;
    u.window().set_size(LogicalSize::new(920., 690.));
    scene(&off, &u, &app, out, "04-restored-viewport.png")?;
    expect(
        at() == y1,
        "logical viewport resize round-trip was unstable",
    )?;
    println!("PASS tab state: same-tab remount restores nested details, other container sees authored defaults, Reload and edited file reset; height-only resize updates independent viewport layout.");
    println!("PASS native HTML disclosure: nested pointer/Tab/Enter/Space, hidden find results, reopened child state and unchanged tab/address. Local article only.");
    Ok(())
}

pub fn tabs(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("notes.html");
    fs::write(&seed,"<title>Notebook</title><p><a href='other.html'>Open the study</a></p><p><a href='https://invalid.example'>Unavailable site</a></p>").map_err(|e|e.to_string())?;
    fs::write(
        tmp.path().join("other.html"),
        "<title>Study</title><a href='notes.html'>Back to notes</a>",
    )
    .map_err(|e| e.to_string())?;
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(850., 600.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    scene(&off, &u, &app, out, "01-tab.png")?;
    let middle = |query: &str| -> Result<(), String> {
        let p = {
            let a = app.borrow();
            let sc = a.scene.as_ref().unwrap();
            let r = sc.find(query, 1).first().ok_or("link absent")?.bounds[0];
            LogicalPosition::new(
                u.get_page_origin_x() + (r.x + r.w / 2) as f32,
                u.get_page_origin_y() + (r.y + r.h / 2) as f32,
            )
        };
        u.window()
            .dispatch_event(WindowEvent::PointerMoved { position: p });
        u.window().dispatch_event(WindowEvent::PointerPressed {
            position: p,
            button: PointerEventButton::Middle,
        });
        u.window().dispatch_event(WindowEvent::PointerReleased {
            position: p,
            button: PointerEventButton::Middle,
        });
        Ok(())
    };
    let original = app.borrow().browser.active().id;
    middle("Open the study")?;
    expect(
        app.borrow().browser.active().id == original && app.borrow().browser.tabs.len() == 2,
        "middle click did not preserve foreground",
    )?;
    let child = app.borrow().browser.tabs[1].clone();
    expect(
        child.title == "Study" && child.container == app.borrow().browser.active().container,
        "background changed title/scope",
    )?;
    middle("Unavailable site")?;
    expect(
        app.borrow().browser.tabs.len() == 2,
        "unsupported address added a background tab",
    )?;
    chord(
        &u,
        Key::Control,
        slint::SharedString::from(Key::Tab).as_str(),
    );
    expect(
        app.borrow().browser.active().id == child.id,
        "cannot visit background article",
    )?;
    chord(&u, Key::Control, "w");
    expect(
        app.borrow().browser.active().id == original && app.borrow().browser.tabs.len() == 1,
        "unexpected close result",
    )?;
    let ctrl: SharedString = Key::Control.into();
    let shift: SharedString = Key::Shift.into();
    u.window()
        .dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
    u.window().dispatch_event(WindowEvent::KeyPressed {
        text: shift.clone(),
    });
    key(&u, "T".into());
    u.window()
        .dispatch_event(WindowEvent::KeyReleased { text: shift });
    u.window()
        .dispatch_event(WindowEvent::KeyReleased { text: ctrl });
    expect(
        app.borrow().browser.active().id == child.id
            && app.borrow().browser.active().title == "Study",
        "Ctrl+Shift+T did not reopen exact tab",
    )?;
    scene(&off, &u, &app, out, "02-reopened.png")?;
    println!("PASS native tab input: background middle click retains current tab and container; unsupported target creates no ghost tab; Ctrl+Tab, Ctrl+W and Ctrl+Shift+T recover the same tab ID, article and scope.");
    chord(&u, Key::Control, SharedString::from(Key::Tab).as_str());
    expect(
        app.borrow().browser.active().id == original,
        "could not refocus original article",
    )?;
    scene(&off, &u, &app, out, "03-original.png")?;
    let pos = {
        let a = app.borrow();
        let r = a.scene.as_ref().unwrap().find("Open the study", 1)[0].bounds[0];
        LogicalPosition::new(
            u.get_page_origin_x() + (r.x + r.w / 2) as f32,
            u.get_page_origin_y() + (r.y + r.h / 2) as f32,
        )
    };
    let ctrl: SharedString = if cfg!(target_os = "macos") {
        Key::Meta
    } else {
        Key::Control
    }
    .into();
    u.window()
        .dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
    u.window()
        .dispatch_event(WindowEvent::PointerMoved { position: pos });
    u.window().dispatch_event(WindowEvent::PointerPressed {
        position: pos,
        button: PointerEventButton::Left,
    });
    // Real users can release Cmd/Ctrl a little sooner than the mouse button.
    u.window()
        .dispatch_event(WindowEvent::KeyReleased { text: ctrl.clone() });
    u.window().dispatch_event(WindowEvent::PointerReleased {
        position: pos,
        button: PointerEventButton::Left,
    });
    expect(
        app.borrow().browser.active().id == original && app.borrow().browser.tabs.len() == 3,
        "modifier-click stole focus or did not open a background tab",
    )?;
    key(&u, Key::Tab.into());
    u.window()
        .dispatch_event(WindowEvent::KeyPressed { text: ctrl.clone() });
    key(&u, Key::Return.into());
    u.window()
        .dispatch_event(WindowEvent::KeyReleased { text: ctrl });
    expect(
        app.borrow().browser.active().id == original && app.borrow().browser.tabs.len() == 4,
        "Cmd/Ctrl+Enter did not keep the focused local page in front",
    )?;
    println!("PASS local link: middle, modifier-click, and modifier+Enter open in the background without changing the foreground document.");
    Ok(())
}

/// All suggestions come from already scoped state or this known bundled catalog. Real typing,
/// arrows, Enter, Escape and a pointer pick go through the ordinary editable widgets.
pub fn address(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let profile = Profile(tmp.path().join("profile"));
    let seed = profile.built_in()?;
    let app = Rc::new(RefCell::new(App::new(&u, &seed, false)?));
    app.borrow_mut().bind_profile(profile, false);
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(1000., 650.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    u.invoke_focus_address();
    let type_text = |q: &str| {
        for c in q.chars() {
            key(&u, c.to_string().into());
        }
    };
    type_text("spec");
    expect(
        u.get_completion_visible()
            && u.get_completions()
                .row_data(0)
                .is_some_and(|r| r.title.as_str() == "Specimen Cards"),
        "ordinary typing did not suggest a bundled local title",
    )?;
    expect(
        u.get_address() == "spec" && u.get_address_focused(),
        "autocomplete replaced typing or moved focus",
    )?;
    key(&u, Key::DownArrow.into());
    expect(
        u.get_completion_active() == 0,
        "Down arrow did not select a result",
    )?;
    scene(&off, &u, &app, out, "01-address.png")?;
    key(&u, Key::Return.into());
    expect(
        app.borrow()
            .browser
            .active()
            .title
            .contains("Specimen Cards")
            && !u.get_completion_visible(),
        "Enter did not navigate selected result",
    )?;
    chord(&u, Key::Control, "l");
    type_text("folded");
    key(&u, Key::Escape.into());
    expect(
        u.get_address() == "folded" && !u.get_completion_visible(),
        "Escape erased raw text or stayed open",
    )?;
    chord(&u, Key::Control, "l");
    type_text("record");
    expect(u.get_completion_visible(), "pointer test lacked result")?;
    click(
        &u,
        u.get_completion_left() + 30.,
        u.get_completion_top() + 21.,
    );
    expect(
        app.borrow()
            .browser
            .active()
            .title
            .contains("Materials Ledger"),
        "pointer row did not open local record",
    )?;
    chord(&u, Key::Control, "t");
    app.borrow_mut().action("classic")?;
    click(
        &u,
        u.get_classic_field_left() + 54.,
        u.get_classic_field_top() + 20.,
    );
    type_text("Letter");
    expect(
        u.get_completion_visible() && u.get_completion_source() == 2 && !u.get_address_focused(),
        "Classic search not an independent editable field",
    )?;
    scene(&off, &u, &app, out, "02-classic-search.png")?;
    key(&u, Key::Return.into());
    expect(
        app.borrow().browser.active().title.contains("Letterforms"),
        "Classic Enter did not navigate ordinary local title",
    )?;
    chord(&u, Key::Control, "l");
    type_text("https://no-network.invalid");
    expect(
        !u.get_completion_visible(),
        "nonlocal unsupported input triggered suggestions",
    )?;
    key(&u, Key::Return.into());
    expect(
        app.borrow().browser.active().title.contains("Letterforms"),
        "unsupported URL navigated",
    )?;
    chord(&u, Key::Control, "t");
    expect(
        u.get_classic_query().is_empty(),
        "new Classic tab carried over old search text",
    )?;
    u.window().set_size(LogicalSize::new(390., 520.));
    scene(&off, &u, &app, out, "03-narrow-empty.png")?;
    u.invoke_focus_address();
    type_text("workbench");
    key(&u, Key::UpArrow.into());
    let last = u.get_completions().row_count() as i32 - 1;
    expect(
        last >= 3 && u.get_completion_active() == last && u.get_completion_visible(),
        "narrow suggestion list or Up wrap failed",
    )?;
    scene(&off, &u, &app, out, "04-narrow-results.png")?;
    key(&u, Key::Escape.into());
    chord(&u, Key::Control, "l");
    type_text("engawa");
    let row = u
        .get_completions()
        .row_data(0)
        .ok_or("Missing bundled art study in the address catalog")?;
    expect(
        row.title == "The engawa",
        "Wrong bundled picture suggestion",
    )?;
    key(&u, Key::DownArrow.into());
    key(&u, Key::Return.into());
    scene(&off, &u, &app, out, "05-local-picture.png")?;
    let a = app.borrow();
    let sc = a.scene.as_ref().ok_or("Bundled picture did not open")?;
    expect(
        a.browser.active().title == "The engawa"
            && sc.warnings.is_empty()
            && sc
                .ops()
                .iter()
                .any(|op| matches!(op,katakage::layout::Op::Image(_,im) if im.width>100)),
        "Bundled gallery was present in the checkout but missing from a clean user profile",
    )?;
    println!("PASS address + Classic: genuine edit focus, scoped bundled titles, Up/Down + Enter, Escape preserving raw input, click result, independent Classic field, no network on unsupported address.");
    Ok(())
}

pub fn chooser(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = tmp.path().join("workspace");
    let sub = root.join("material");
    fs::create_dir_all(&sub).map_err(|e| e.to_string())?;
    let seed = root.join("index.html");
    let inside = sub.join("日本 #1.HTM");
    let outside = tmp.path().join("outside.html");
    for (p, body) in [
        (&seed, "<title>Notebook</title>"),
        (&inside, "<title>Paper sample</title>"),
        (&outside, "<title>Outside</title>"),
    ] {
        fs::write(p, body).map_err(|e| e.to_string())?;
    }
    type ReturnPath = Box<dyn FnOnce(Option<PathBuf>)>;
    #[derive(Default)]
    struct Choose {
        cb: RefCell<Option<ReturnPath>>,
        calls: std::cell::Cell<usize>,
        dir: RefCell<PathBuf>,
    }
    impl picker::DocumentPicker for Choose {
        fn pick(
            &self,
            _: &ShellWindow,
            dir: &Path,
            kind: picker::Kind,
            done: ReturnPath,
        ) -> Result<(), String> {
            assert_eq!(kind, picker::Kind::Document);
            self.calls.set(self.calls.get() + 1);
            *self.dir.borrow_mut() = dir.into();
            *self.cb.borrow_mut() = Some(done);
            Ok(())
        }
    }
    let adapter = Rc::new(Choose::default());
    let finish = |path: Option<PathBuf>| -> Result<(), String> {
        (adapter.cb.borrow_mut().take().ok_or("chooser not opened")?)(path);
        Ok(())
    };
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire_with_picker(&u, &app, adapter.clone());
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(850., 600.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    scene(&off, &u, &app, out, "01-initial.png")?;
    if !LOCAL_APPS_AVAILABLE {
        click(&u, 26., 546.);
        let items = u.get_menu_items();
        expect(
            u.get_panel() == "menu"
                && !(0..items.row_count())
                    .filter_map(|i| items.row_data(i))
                    .any(|r| r.action == "apps"),
            "local apps leaked into ordinary menu",
        )?;
        u.invoke_action("apps".into());
        expect(
            u.get_panel() != "apps"
                && app.borrow().browser.apps.is_empty()
                && app.borrow().opened_apps.is_empty(),
            "ordinary build allowed the hidden registration",
        )?;
        u.invoke_action("dismiss".into());
        u.invoke_focus_page();
    }
    let original = app.borrow().browser.active().id;
    chord(&u, Key::Control, "o");
    chord(&u, Key::Control, "o");
    expect(
        adapter.calls.get() == 1 && *adapter.dir.borrow() == root.canonicalize().unwrap(),
        "two dialogs opened, or chooser started outside trusted root",
    )?;
    finish(None)?;
    expect(
        app.borrow().browser.active().title == "Notebook",
        "Cancel navigated",
    )?;
    chord(&u, Key::Control, "o");
    finish(Some(outside))?;
    expect(
        app.borrow().browser.active().title == "Notebook"
            && u.get_notice().contains("inside this workspace"),
        "unscoped selection opened a document",
    )?;
    chord(&u, Key::Control, "o");
    finish(Some(inside.clone()))?;
    expect(
        app.borrow().browser.active().title == "Paper sample"
            && app.borrow().browser.active().id == original,
        "legitimate subfolder choice failed or changed identity",
    )?;
    expect(
        u.get_address().contains("%23"),
        "literal # in the filename was mistaken for a fragment",
    )?;
    scene(&off, &u, &app, out, "02-open-local.png")?;
    // A round trip alone let a blank pair of kanji slip through. Change only the
    // order of these two equal-width glyphs and compare the ordinary address pixels.
    let actual = u.get_address();
    u.set_address(actual.replace("日本", "本日").into());
    scene(&off, &u, &app, out, "03-kana-control.png")?;
    let a = image::open(out.join("02-open-local.png"))
        .map_err(|e| e.to_string())?
        .to_rgb8();
    let b = image::open(out.join("03-kana-control.png"))
        .map_err(|e| e.to_string())?
        .to_rgb8();
    let changed = (11..44)
        .flat_map(|y| (200..760).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let p = a.get_pixel(x, y);
            let q = b.get_pixel(x, y);
            p[0].abs_diff(q[0]) > 24
        })
        .count();
    expect(
        changed >= 16,
        "Japanese path glyphs were blank or indistinguishable in the visible address bar",
    )?;
    u.set_address(actual);
    chord(&u, Key::Control, "o");
    expect(
        *adapter.dir.borrow() == sub.canonicalize().unwrap(),
        "chooser forgot actual current document's folder",
    )?;
    chord(&u, Key::Control, "t");
    finish(Some(inside))?;
    expect(
        app.borrow().browser.active().place() == &Place::New
            && u.get_notice().contains("active tab changed"),
        "stale chooser result overwrote a new tab",
    )?;
    // Use the ordinary shell file-open/reload flow and the same path for both images.
    // Replace only the repository's public fixture copy in this disposable directory.
    let type_page = root.join("author-fonts.html");
    let type_html = include_str!("../../../fixtures/workbench/author-fonts.html");
    fs::write(&type_page, type_html).map_err(|e| e.to_string())?;
    chord(&u, Key::Control, "o");
    finish(Some(type_page.clone()))?;
    expect(
        app.borrow().browser.active().title == "A morning at the library",
        "authored type specimen did not open through the real chooser route",
    )?;
    scene(&off, &u, &app, out, "04-authored-article.png")?;
    let first = app
        .borrow()
        .scene
        .as_ref()
        .and_then(|s| s.find("reading room", 1).into_iter().next())
        .ok_or("authored article text not searchable")?;
    let substitute = type_html
        .replace(
            "font-family:\"The editor's first choice\", serif",
            "font-family:sans-serif",
        )
        .replace("font-family:monospace", "font-family:sans-serif");
    expect(substitute != type_html, "authored reference did not change")?;
    fs::write(&type_page, substitute).map_err(|e| e.to_string())?;
    key(&u, Key::F5.into());
    scene(&off, &u, &app, out, "05-same-article-sans.png")?;
    let first_path = out.join("04-authored-article.png");
    let second_path = out.join("05-same-article-sans.png");
    let serif = image::open(first_path)
        .map_err(|e| e.to_string())?
        .to_rgb8();
    let sans = image::open(second_path)
        .map_err(|e| e.to_string())?
        .to_rgb8();
    let ox = u.get_page_origin_x().ceil() as u32;
    let oy = u.get_page_origin_y().ceil() as u32;
    let delta = (oy + 13..serif.height() - 25)
        .flat_map(|y| (ox + 13..serif.width() - 28).map(move |x| (x, y)))
        .filter(|&(x, y)| serif.get_pixel(x, y)[0].abs_diff(sans.get_pixel(x, y)[0]) > 30)
        .count();
    expect(
        !first.bounds.is_empty() && delta > 500,
        "HTML font changes were not visible in article pixels",
    )?;
    // Mirror the production Windows probe (same leaf, HTML and requested
    // action). The OS adapter remains the only substituted component here.
    let native_leaf = root.join("Native chooser sample.html");
    fs::write(
        &native_leaf,
        "<title>Chosen by native dialog</title><h1>Native picker receipt</h1>",
    )
    .map_err(|e| e.to_string())?;
    u.invoke_action("choose-document".into());
    finish(Some(native_leaf.clone()))?;
    scene(&off, &u, &app, out, "06-native-fixture-control.png")?;
    let b = app.borrow();
    expect(
        b.browser.active().address() == "katakage://local/Native%20chooser%20sample.html"
            && u.get_address() == "katakage://local/Native%20chooser%20sample.html"
            && u.get_window_title() == "Chosen by native dialog | Katakage"
            && b.view
                .as_ref()
                .is_some_and(|v| v.local_path() == native_leaf.canonicalize().ok().as_deref())
            && b.scene
                .as_ref()
                .is_some_and(|s| !s.find("Native picker receipt", 1).is_empty()),
        "native-dialog fixture did not survive the ordinary app callback and layout",
    )?;
    println!("PASS chooser route: ordinary Ctrl+O, single pending dialog, cancel without navigation, outside root rejected, Japanese/# local filename opened, old tab cannot overwrite new one. Test adapter supplied dialog responses; not an OS chooser validation.");
    Ok(())
}

pub fn semantics(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let home = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = home.path().join("index.html");
    fs::write(&seed,r#"<title>Cabinet notebook</title><h1>Cabinet</h1><p><a aria-label="Read the score" href="study.html">visible text</a></p><p><a aria-hidden="true" href="study.html">Silent control</a></p><p><input type="checkbox" id="pin"><label for="pin">Pin bookmark</label></p>
<p><label><input type="radio" name="size" checked>Compact</label> <label><input type="radio" name="size">Roomy</label></p>
<p><input type="checkbox" aria-label="Locked flag" disabled checked></p>
<p><input type="radio" aria-label="Invisible choice" aria-hidden="true"></p><div style="height:1400px">Tall shelf</div><h2>Late chapter</h2>"#).map_err(|e|e.to_string())?;
    fs::write(
        home.path().join("study.html"),
        "<title>Read score</title><h1>Second leaf</h1>",
    )
    .map_err(|e| e.to_string())?;
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(850., 600.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    scene(&off, &u, &app, out, "01-semantic-page.png")?;
    let first: Vec<_> = u.get_page_semantics().iter().collect();
    expect(
        first
            .iter()
            .any(|e| e.name == "Cabinet" && !e.actionable && e.detail.contains("level 1")),
        "heading semantics missing",
    )?;
    expect(
        !first
            .iter()
            .any(|e| e.name.contains("Silent control") || e.name.contains("Late chapter")),
        "hidden/offscreen name announced on initial viewport",
    )?;
    let get = |name: &str| {
        u.get_page_semantics()
            .iter()
            .find(|e| e.name.as_str() == name)
            .ok_or_else(|| format!("Missing visible semantic: {name}"))
    };
    let pin = get("Pin bookmark")?;
    let locked = get("Locked flag")?;
    expect(
        pin.kind == "checkbox"
            && !pin.checked
            && pin.actionable
            && locked.checked
            && locked.disabled
            && !locked.actionable
            && !u.invoke_activate_semantic(locked.generation, locked.id),
        "checkbox states, labels or disabled gate incorrect",
    )?;
    expect(
        get("Invisible choice").is_err(),
        "an aria-hidden choice was published",
    )?;
    expect(
        u.invoke_activate_semantic(pin.generation, pin.id)
            && get("Pin bookmark")?.checked
            && !u.invoke_activate_semantic(pin.generation, pin.id),
        "checkbox did not toggle, or stale generation was accepted",
    )?;
    let compact = get("Compact")?;
    let roomy = get("Roomy")?;
    expect(
        compact.checked
            && roomy.kind == "radio"
            && !roomy.checked
            && roomy.detail.contains("not selected")
            && u.invoke_activate_semantic(roomy.generation, roomy.id),
        "radio initial state or action missing",
    )?;
    expect(
        !get("Compact")?.checked
            && get("Roomy")?.checked
            && get("Roomy")?.detail == "Radio option, selected",
        "radio group did not update both states",
    )?;
    let old_choice = get("Pin bookmark")?;
    scene(&off, &u, &app, out, "01b-provider-check-and-radio.png")?;
    let link = u
        .get_page_semantics()
        .iter()
        .find(|e| e.name == "Read the score" && e.actionable)
        .ok_or("link accessible name did not honor aria-label")?;
    let old = (link.generation, link.id);
    let current = app.borrow().browser.active().id;
    expect(
        u.invoke_activate_semantic(old.0, old.1),
        "named visible local link could not be activated",
    )?;
    scene(&off, &u, &app, out, "02-followed.png")?;
    expect(
        u.get_window_title().contains("Read score") && app.borrow().browser.active().id == current,
        "provider action opened wrong tab/document",
    )?;
    expect(
        u.get_page_semantics()
            .iter()
            .any(|e| e.name == "Second leaf")
            && !u.invoke_activate_semantic(old.0, old.1)
            && !u.invoke_activate_semantic(old_choice.generation, old_choice.id),
        "stale accessibility action crossed document boundary",
    )?;
    println!("PASS component semantics: headings/links, checked checkbox, disabled rejection, mutually exclusive radio options, hidden/offscreen filtering, stale generation and cross-document rejection. Not a physical screen reader or IME test.");
    Ok(())
}

pub fn choices(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let d = tempfile::tempdir().map_err(|e| e.to_string())?;
    let p = Profile(d.path().join("profile"));
    let seed = p
        .built_in()?
        .parent()
        .unwrap()
        .join("workbench/choices.html");
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(1100., 850.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    scene(&off, &u, &app, out, "01-authored.png")?;
    let tab = app.borrow().browser.active().id;
    let state = |name: &str| -> Result<bool, String> {
        let a = app.borrow();
        let s = a.scene.as_ref().ok_or("missing page")?;
        Ok(s.choices()
            .iter()
            .find(|c| c.label.as_deref() == Some(name))
            .ok_or_else(|| format!("choice missing: {name}"))?
            .checked)
    };
    let clicked = |label: &str| -> Result<(), String> {
        let (r, scroll) = {
            let a = app.borrow();
            let s = a.scene.as_ref().ok_or("missing page")?;
            (
                s.find(label, 1)
                    .first()
                    .ok_or_else(|| format!("visible label missing: {label}"))?
                    .bounds[0],
                a.browser.active().scroll,
            )
        };
        click(
            &u,
            u.get_page_origin_x() + (r.x + r.w / 2) as f32,
            u.get_page_origin_y() + (r.y - scroll + r.h / 2) as f32,
        );
        Ok(())
    };
    expect(
        !state("Include field notes")?
            && state("Include sketches")?
            && state("Plain")?
            && !state("Cream")?,
        "authored choice defaults differ",
    )?;
    u.invoke_focus_page();
    key(&u, Key::Tab.into());
    key(&u, " ".into());
    expect(
        state("Include field notes")?,
        "Tab and Space did not check a genuine HTML checkbox",
    )?;
    clicked("Cream")?;
    expect(
        state("Cream")? && !state("Plain")?,
        "radio label did not exclusively select its group",
    )?;
    for (direction, label) in [
        (Key::RightArrow, "Plain"),
        (Key::UpArrow, "Cream"),
        (Key::DownArrow, "Plain"),
        (Key::LeftArrow, "Cream"),
    ] {
        key(&u, direction.into());
        let focused = {
            let a = app.borrow();
            let sc = a.scene.as_ref().ok_or("Missing page after radio key")?;
            sc.choices()
                .iter()
                .find(|c| Some(c.node_id()) == a.page_focus.id)
                .and_then(|c| c.label.clone())
        };
        expect(
            state(label)? && focused.as_deref() == Some(label) && !state("Unavailable")?,
            "Arrow key did not wrap to the next enabled radio and move the actual page focus",
        )?;
    }
    key(&u, Key::Tab.into());
    {
        let a = app.borrow();
        let target = a.scene.as_ref().and_then(|s| a.page_focus.target(s));
        expect(
            matches!(
                target.map(|t| t.interaction),
                Some(katakage::layout::Interaction::Link("gallery.html"))
            ),
            "Tab did not leave the radio group in a single step",
        )?;
    }
    chord(&u, Key::Shift, SharedString::from(Key::Tab).as_str());
    {
        let a = app.borrow();
        let c = a.scene.as_ref().and_then(|sc| {
            sc.choices()
                .iter()
                .find(|c| Some(c.node_id()) == a.page_focus.id)
        });
        expect(
            c.and_then(|c| c.label.as_deref()) == Some("Cream"),
            "Shift+Tab did not return to selected member",
        )?;
    }
    clicked("Unavailable")?;
    expect(!state("Unavailable")?, "disabled checkbox was modified")?;
    scene(&off, &u, &app, out, "02-chosen.png")?;
    app.borrow_mut().action("add-container:Reading")?;
    expect(
        app.borrow().browser.active().id != tab
            && !state("Include field notes")?
            && state("Plain")?,
        "choice state leaked to another tab",
    )?;
    app.borrow_mut().action(&format!("tab:{tab}"))?;
    expect(
        state("Include field notes")? && state("Cream")?,
        "switching tabs lost local choice state",
    )?;
    key(&u, Key::F5.into());
    expect(
        !state("Include field notes")? && state("Plain")?,
        "reload failed to restore authored defaults",
    )?;
    println!("PASS local HTML controls: clicked labels, Tab/Space, disabled choice, radio exclusivity, retained state in original tab only, reload defaults. No submission/network/storage.");
    Ok(())
}

/// OS dialogs are injected, but these actions use the actual menu, keyboard and document loader.
pub fn folders(out: &Path) -> Result<(), String> {
    use slint::Model;
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let old = tmp.path().join("first");
    let fresh = tmp.path().join("second");
    fs::create_dir_all(&old)
        .and_then(|_| fs::create_dir_all(&fresh))
        .map_err(|e| e.to_string())?;
    let first = old.join("notes.html");
    let second = fresh.join("notes.html");
    fs::write(
        &first,
        "<title>Old sketchbook</title><h1>Private first folder</h1>",
    )
    .and_then(|_| {
        fs::write(
            &second,
            "<title>Second sketchbook</title><h1>New folder</h1>",
        )
    })
    .map_err(|e| e.to_string())?;
    type Done = Box<dyn FnOnce(Option<PathBuf>)>;
    #[derive(Default)]
    struct Picker(RefCell<Option<(picker::Kind, Done)>>, std::cell::Cell<bool>);
    impl picker::DocumentPicker for Picker {
        fn pick(
            &self,
            _u: &ShellWindow,
            _dir: &Path,
            k: picker::Kind,
            done: Done,
        ) -> Result<(), String> {
            if self.1.replace(false) {
                return Err("Fixture dialog could not start.".into());
            }
            if self.0.borrow().is_some() {
                return Err("duplicate chooser".into());
            }
            *self.0.borrow_mut() = Some((k, done));
            Ok(())
        }
    }
    let adapter = Rc::new(Picker::default());
    let last_take = std::cell::Cell::new(0usize);
    let take = |kind| -> Result<Done, String> {
        let step = last_take.get() + 1;
        last_take.set(step);
        let (actual, cb) = adapter.0.borrow_mut().take().ok_or_else(|| {
            format!(
                "no chooser at step {step}, panel={}, notice={}",
                u.get_panel(),
                u.get_notice()
            )
        })?;
        expect(actual == kind, "wrong chooser kind")?;
        Ok(cb)
    };
    let a = Rc::new(RefCell::new(App::new(&u, &first, true)?));
    let prof = tmp.path().join("profile");
    a.borrow_mut().bind_profile(Profile(prof.clone()), true);
    wire_with_picker(&u, &a, adapter.clone());
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(850., 600.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    a.borrow_mut().sync_views(true);
    u.invoke_action("bookmark".into());
    let select_folder = |save: Option<&str>| -> Result<(), String> {
        click(&u, 25., 546.);
        expect(
            u.get_panel() == "menu",
            "ellipsis did not open the actual menu",
        )?;
        let menu = u.get_menu_items();
        let row = (0..menu.row_count())
            .find(|&n| {
                menu.row_data(n)
                    .is_some_and(|r| r.action == "choose-folder")
            })
            .ok_or("folder selection missing from actual menu")?;
        if let Some(name) = save {
            scene(&off, &u, &a, out, name)?;
        }
        let h = (66. + 36. * menu.row_count() as f32).min(582.);
        click(&u, 126., 600. - 10. - h + 47. + row as f32 * 36. + 17.);
        Ok(())
    };
    adapter.1.set(true);
    select_folder(None)?;
    expect(
        u.get_notice().contains("could not start") && a.borrow().pending_document.is_none(),
        "platform launch error hidden or dialog left pending",
    )?;
    chord(&u, Key::Control, "o");
    take(picker::Kind::Document)?(None);
    select_folder(Some("01-menu.png"))?;
    take(picker::Kind::Folder)?(None);
    expect(
        a.borrow().browser.active().title == "Old sketchbook",
        "Cancel lost the active document",
    )?;
    select_folder(None)?;
    take(picker::Kind::Folder)?(Some(first.clone()));
    expect(
        a.borrow().browser.active().title == "Old sketchbook" && u.get_notice().contains("folder"),
        "a file was accepted as a directory",
    )?;
    // A regular file cannot hold a writable profile directory on any platform,
    // even when a test process happens to have elevated privileges.
    let bad_profile = tmp.path().join("not-a-directory");
    fs::write(&bad_profile, b"preserve").map_err(|e| e.to_string())?;
    a.borrow_mut().profile = Some(Profile(bad_profile.clone()));
    select_folder(None)?;
    take(picker::Kind::Folder)?(Some(fresh.clone()));
    expect(
        a.borrow().browser.active().title == "Old sketchbook"
            && a.borrow().browser.bookmarks.len() == 1
            && u.get_notice().contains("Nothing was changed")
            && fs::read(&bad_profile).map_err(|e| e.to_string())? == b"preserve",
        "failed durable save lost the old folder's state or altered an unrelated file",
    )?;
    a.borrow_mut().profile = Some(Profile(prof.clone()));
    chord(&u, Key::Control, "o");
    take(picker::Kind::Document)?(Some(second.clone()));
    expect(
        a.borrow().browser.active().title == "Old sketchbook",
        "Ctrl+O widened scope before permission",
    )?;
    select_folder(None)?;
    take(picker::Kind::Folder)?(Some(fresh.clone()));
    {
        let b = a.borrow();
        expect(
            b.browser.document_root() == fresh.canonicalize().unwrap()
                && b.browser.tabs.len() == 1
                && b.browser.active().place() == &Place::New,
            "fresh root did not start as a blank independent tab",
        )?;
        expect(
            b.browser.bookmarks.is_empty()
                && b.browser.completions("old", false).is_empty()
                && b.view.is_none()
                && b.icons.is_empty()
                && b.query.is_empty()
                && b.document_states.is_empty(),
            "old root retained a document, icon, query or bookmark",
        )?;
        expect(
            u.get_page_semantics().row_count() == 0 && u.get_page_image().size().width == 0,
            "old page projection survived the root change",
        )?;
    }
    expect(
        native_folder_probe::blank_scope(&u, &a.borrow(), &fresh.canonicalize().unwrap()),
        "native receipt disagreed with the rendered blank scope and focus",
    )?;
    key(&u, "r".into());
    expect(
        u.get_address() == "r",
        "new root failed to focus the real address field",
    )?;
    scene(&off, &u, &a, out, "02-new-root.png")?;
    chord(&u, Key::Control, "o");
    take(picker::Kind::Document)?(Some(first.clone()));
    expect(
        a.borrow().view.is_none(),
        "original document remained authorized after changing folder",
    )?;
    chord(&u, Key::Control, "o");
    take(picker::Kind::Document)?(Some(second.clone()));
    expect(
        a.borrow().browser.active().title == "Second sketchbook",
        "same-named file in the selected folder was not loaded",
    )?;
    expect(
        native_folder_probe::new_document(
            &u,
            &a.borrow(),
            &second.canonicalize().unwrap(),
            "Second sketchbook",
            "New folder",
            "Private first folder",
        ),
        "native receipt did not identify precisely the rendered second-folder document",
    )?;
    scene(&off, &u, &a, out, "03-open-second.png")?;
    // A previous callback must not consume or overwrite a NEW root's valid pending dialog.
    chord(&u, Key::Control, "o");
    let stale = take(picker::Kind::Document)?;
    a.borrow_mut().choose_root(&old)?;
    expect(
        a.borrow().browser.active().place() == &Place::New
            && a.borrow().browser.bookmarks.len() == 1,
        "returning to root lost its saved bookmark or opened an old page",
    )?;
    chord(&u, Key::Control, "o");
    let live = take(picker::Kind::Document)?;
    stale(Some(second));
    expect(
        a.borrow().pending_document.is_some() && a.borrow().view.is_none(),
        "stale callback canceled the current root's chooser",
    )?;
    live(Some(first));
    expect(
        a.borrow().browser.active().title == "Old sketchbook",
        "live chooser was overwritten by a stale one",
    )?;
    let stored = Profile(prof)
        .read()?
        .ok_or("scoped sessions were not saved")?;
    expect(
        stored.sessions.len() == 2,
        "the two scopes were not saved independently",
    )?;
    println!("PASS explicit folder chooser: actual menu click; cancel and non-folder safe; fresh scoped tabs, address focus and no old bookmarks, suggestions, paint or accessibility tree; same-named documents isolated, stale callbacks ignored, original bookmarks retained upon explicit return. Injected dialog, not a native OS picker test.");
    Ok(())
}

#[cfg(any(target_os = "windows", feature = "qa-local-apps"))]
pub(super) fn click_app_menu(u: &ShellWindow, act: &str) -> Result<(), String> {
    let logical_height = u.window().size().height as f32 / u.window().scale_factor();
    let m = u.get_menu_items();
    let k = (0..m.row_count())
        .find(|&i| m.row_data(i).is_some_and(|r| r.action.as_str() == act))
        .ok_or_else(|| format!("Missing {act} under {}", u.get_panel()))?;
    let note = !u.get_panel_note().is_empty();
    let field = u.get_panel() == "install-app";
    let h = (66.
        + 36. * m.row_count() as f32
        + if note { 55. } else { 0. }
        + if field { 41. } else { 0. })
    .min(logical_height - 18.);
    let y = logical_height - 10. - h
        + 47.
        + if note { 54. } else { 0. }
        + if field { 38. } else { 0. }
        + k as f32 * 36.
        + 17.;
    click(u, 110., y);
    Ok(())
}

/// A second generated ShellWindow gets its own software adapter. A same-window
/// mock cannot prove app identity, page links, focus or independent lifetime.
#[cfg(any(target_os = "windows", feature = "qa-local-apps"))]
pub fn local_apps(out: &Path) -> Result<(), String> {
    struct Multi(Rc<RefCell<Vec<Rc<MinimalSoftwareWindow>>>>);
    impl Platform for Multi {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            let w = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
            self.0.borrow_mut().push(w.clone());
            Ok(w)
        }
    }
    let wins = Rc::new(RefCell::new(Vec::new()));
    slint::platform::set_platform(Box::new(Multi(wins.clone()))).map_err(|e| e.to_string())?;
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("old/notes.html");
    let next = tmp.path().join("new/notes.html");
    for p in [&seed, &next] {
        fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    }
    fs::write(
        &seed,
        "<title>Field guide</title><meta name='application-name' content='Pocket guide'><h1>Reading room</h1><a href='chapter.html'>Go to chapter</a>",
    )
    .and_then(|_| {
        fs::write(
            seed.with_file_name("chapter.html"),
            "<title>Second chapter</title><h1>Second local chapter</h1>",
        )
    })
    .and_then(|_| fs::write(&next, "<title>Other folder</title><h1>Wrong scope</h1>"))
    .map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let a = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    let prof = tmp.path().join("profile");
    a.borrow_mut().bind_profile(Profile(prof.clone()), true);
    wire(&u, &a);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(850., 600.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    a.borrow_mut().sync_views(true);
    let select = |act: &str| click_app_menu(&u, act);
    let open_list = || -> Result<(), String> {
        click(&u, 26., 546.);
        expect(u.get_panel() == "menu", "app test ellipsis")?;
        select("apps")
    };
    // Switching the page must dismiss an unfinished save, rather than silently
    // associating its name with the next page. Use the same typed address path.
    open_list()?;
    select("install-app")?;
    u.invoke_open_address("chapter.html".into());
    expect(
        u.get_panel() != "install-app" && u.get_window_title().contains("Second chapter"),
        "navigation left a stale save action",
    )?;
    u.invoke_action("confirm-app".into());
    expect(
        a.borrow().browser.apps.is_empty(),
        "stale save registered the wrong document",
    )?;
    u.invoke_open_address("notes.html".into());
    open_list()?;
    select("install-app")?;
    expect(
        u.get_panel() == "install-app" && u.get_app_name() == "Pocket guide",
        "app install name",
    )?;
    scene(&wins.borrow()[0].clone(), &u, &a, out, "01-install.png")?;
    // Edit the actual field, not AppState.
    for ch in "Reader".chars() {
        key(&u, ch.to_string().into());
    }
    expect(
        u.get_app_name() == "Reader",
        "name input didn't accept keyboard focus",
    )?;
    select("app-identity:isolated")?;
    select("confirm-app")?;
    expect(
        u.get_panel() == "app-info:1" && a.borrow().browser.apps.len() == 1,
        "app registration was not saved",
    )?;
    select("launch-app:1")?;
    expect(
        a.borrow().opened_apps.len() == 1 && wins.borrow().len() == 2,
        "no independent window",
    )?;
    let child = a.borrow().opened_apps[0].1.clone_strong();
    // The Winit resize and the engine's next frame are independent. Verify that
    // the same real component would not display an unfinished bootstrap frame.
    // This check doesn't draw the stale texture or require a native OS backend.
    let latest = child.get_page_image();
    let tiny = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(1, 1);
    child.set_page_image(slint::Image::from_rgb8(tiny));
    expect(
        !child.get_page_surface_ready(),
        "bootstrap texture exposed as full-window document",
    )?;
    child.set_page_image(latest);

    child.window().set_size(LogicalSize::new(660., 420.));
    child
        .window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    child.invoke_focus_page();
    let tick = || {
        std::thread::sleep(Duration::from_millis(24));
        slint::platform::update_timers_and_animations();
    };
    for _ in 0..5 {
        let _ = child.get_viewport_width();
        tick();
    }
    expect(
        child.get_standalone()
            && child.get_window_title() == "Reader"
            && child.get_app_icon().size().width == 64
            && child.get_address().ends_with("notes.html")
            && child.get_viewport_width() >= 659.
            && child.get_page_image().size().width >= 659,
        &format!(
            "child standalone={} title={:?} address={:?} viewport={} image={:?}",
            child.get_standalone(),
            child.get_window_title(),
            child.get_address(),
            child.get_viewport_width(),
            child.get_page_image().size()
        ),
    )?;
    chord(&child, Key::Control, "l");
    chord(&child, Key::Control, "t");
    expect(
        !child.get_address_focused() && !child.get_is_new(),
        "browser keyboard shortcut escaped app",
    )?;
    let before = child.get_page_image();
    let id = child.get_page_semantics();
    let row = (0..id.row_count())
        .filter_map(|i| id.row_data(i))
        .find(|r| r.name.contains("Go to chapter") && r.actionable)
        .ok_or("no visible chapter link in child")?;
    click(&child, row.left as f32 + 2., row.top as f32 + 2.);
    tick();
    expect(
        child.get_address().ends_with("chapter.html")
            && child.get_back_enabled()
            && child.get_page_image() != before
            && u.get_address().ends_with("notes.html"),
        "child navigation leaked into parent or did not render",
    )?;
    child.invoke_action("back".into());
    let off = wins.borrow()[1].clone();
    let sz = child.window().size();
    let mut px = vec![Rgb8Pixel::default(); (sz.width * sz.height) as usize];
    child.window().request_redraw();
    tick();
    expect(
        off.draw_if_needed(|r| {
            r.render(&mut px, sz.width as usize);
        }),
        "empty child raster",
    )?;
    let rgb: Vec<u8> = px.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    image::save_buffer(
        out.join("02-app-window.png"),
        &rgb,
        sz.width,
        sz.height,
        image::ColorType::Rgb8,
    )
    .map_err(|e| e.to_string())?;
    a.borrow_mut().choose_root(next.parent().unwrap())?;
    expect(
        !child.window().is_visible()
            && a.borrow().opened_apps.is_empty()
            && a.borrow().browser.apps.is_empty(),
        "root switch retained app registration or child window",
    )?;
    a.borrow_mut().choose_root(seed.parent().unwrap())?;
    expect(
        a.borrow().browser.apps.len() == 1,
        "original folder didn't restore installed app",
    )?;
    let saved = Profile(prof.clone())
        .read()?
        .ok_or("missing saved apps profile")?;
    let mut clean = Browser::new(&seed)?;
    clean.restore(
        saved
            .sessions
            .into_iter()
            .find(|s| s.scope() == clean.document_root())
            .ok_or("missing original scope")?,
    )?;
    expect(
        clean.apps.len() == 1 && clean.launch_local_app(1)?.0.name == "Reader",
        "cold restore didn't preserve installation",
    )?;
    open_list()?;
    select("app-info:1")?;
    let bad = tmp.path().join("file-as-dir");
    fs::write(&bad, b"do not touch").map_err(|e| e.to_string())?;
    a.borrow_mut().profile = Some(Profile(bad.clone()));
    select("remove-app:1")?;
    expect(
        a.borrow().browser.apps.len() == 1
            && u.get_notice().contains("not changed")
            && fs::read(&bad).map_err(|e| e.to_string())? == b"do not touch",
        "failed persistence discarded or damaged app",
    )?;
    a.borrow_mut().profile = Some(Profile(prof));
    select("remove-app:1")?;
    expect(
        a.borrow().browser.apps.is_empty() && seed.is_file(),
        "uninstall deleted the page or failed",
    )?;
    println!("PASS (software window backend): ellipsis → Local apps → editable name → separate local space → distinct app window and rendered live link, browser state untouched, folder change closes child, scoped profile restore, failed-save rollback, safe removal. No public networking/PWA/OS shortcut is implemented.");
    Ok(())
}

/// This checks the actual generated Slint item tree immediately below AccessKit,
/// not just the application model. It is not a Windows provider result.
#[cfg(test)]
#[test]
fn native_choice_fixture_reaches_the_compiled_accessibility_tree() {
    use i_slint_core::accessibility::{accessible_descendents, AccessibleStringProperty as Attr};
    use i_slint_core::item_tree::ItemRc;
    use i_slint_core::items::AccessibleRole;
    use i_slint_core::window::WindowInner;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let seed = tmp.path().join("choice.html");
    fs::write(&seed, native_choice_probe::CHOICE_HTML).unwrap();
    let u = ShellWindow::new().unwrap();
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true).unwrap()));
    wire(&u, &app);
    u.show().unwrap();
    u.window().set_size(LogicalSize::new(900., 620.));
    app.borrow_mut().sync_views(true);
    scene(&off, &u, &app, tmp.path(), "own-window.png").unwrap();
    let root = ItemRc::new(WindowInner::from_pub(u.window()).component(), 0);
    let mut stack = vec![root];
    let mut nodes = Vec::new();
    while let Some(node) = stack.pop() {
        stack.extend(accessible_descendents(&node));
        if !node.is_visible() {
            continue;
        }
        let Some(name) = node.accessible_string_property(Attr::Label) else {
            continue;
        };
        if !matches!(
            name.as_str(),
            "Pin fixture" | "Compact fixture" | "Roomy fixture" | "Locked fixture"
        ) {
            continue;
        }
        let r = node.geometry();
        nodes.push((
            name.to_string(),
            node.accessible_role(),
            node.accessible_string_property(Attr::Enabled)
                .map(|s| s.to_string()),
            node.accessible_string_property(Attr::Checked)
                .map(|s| s.to_string()),
            r.size.width > 0. && r.size.height > 0.,
        ));
    }
    for (name, role, enabled, checked) in [
        (
            "Locked fixture",
            AccessibleRole::Checkbox,
            "false",
            Some("true"),
        ),
        (
            "Pin fixture",
            AccessibleRole::Checkbox,
            "true",
            Some("false"),
        ),
        ("Roomy fixture", AccessibleRole::Button, "true", None),
        ("Compact fixture", AccessibleRole::Button, "true", None),
    ] {
        let matched: Vec<_> = nodes
            .iter()
            .filter(|(n, r, _, _, _)| n == name && *r == role)
            .collect();
        assert_eq!(
            matched.len(),
            1,
            "expected one actual generated role for {name}: {nodes:?}"
        );
        let m = matched[0];
        assert_eq!(m.2.as_deref(), Some(enabled), "{name}: enabled");
        assert_eq!(m.3.as_deref(), checked, "{name}: checked");
        assert!(m.4, "{name}: no geometrical bounds");
    }
}

/// Deliver actual wheel and keyboard events to the normal desktop component, then
/// compare the active window's document bitmap with a clean independent paint.
pub fn wheel_scroll(out: &Path) -> Result<(), String> {
    use katakage::paint::ScrollPaint;
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("reading.html");
    let article=format!("<title>Daybook</title><style>body{{background:#eee5df}}p{{margin:0;padding:4px;background:rgba(143,84,119,.15)}}</style><h1>Daybook</h1>{}","<p>Café and tea, with a <a href='chapter.html'>small map</a>.</p>".repeat(55));
    fs::write(&seed, article).map_err(|e| e.to_string())?;
    fs::write(
        tmp.path().join("chapter.html"),
        "<title>Chapter</title><h1>New page</h1>",
    )
    .map_err(|e| e.to_string())?;
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(720., 500.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    scene(&off, &u, &app, out, "01-daybook.png")?;
    let wheel = |dy: f32| {
        u.window().dispatch_event(WindowEvent::PointerScrolled {
            position: LogicalPosition::new(
                u.get_page_origin_x() + 170.,
                u.get_page_origin_y() + 150.,
            ),
            delta_x: 0.,
            delta_y: dy,
        });
    };
    let reference = || -> Result<(), String> {
        let a = app.borrow();
        let sc = a.scene.as_ref().ok_or("Missing scene")?;
        let off = a.browser.active().scroll;
        let mut f = Surface::render_at_scale(sc, a.size.1, off, a.paint_scale);
        a.find.decorate(&mut f, sc.height, off);
        if let Some(sel) = &a.selection.contents {
            f.mark_selection(sel, sc.height, off);
        }
        a.page_focus.ring(sc, &mut f, off);
        let actual = u
            .get_page_image()
            .to_rgb8()
            .ok_or("No displayed RGB document")?;
        expect(
            actual.width() == f.width as u32
                && actual.height() == f.height as u32
                && actual.as_bytes() == f.bytes.as_slice(),
            "Wheel frame differed from independent repaint",
        )
    };
    for (dy, expected) in [(-12., 12), (-20., 32), (8., 24)] {
        wheel(dy);
        reference()?;
        let a = app.borrow();
        expect(
            a.browser.active().scroll == expected
                && matches!(a.last_row_update,Some(ScrollPaint::Reused{repainted_rows}) if repainted_rows==(dy as f32).abs() as usize),
            "Genuine document wheel did not reuse only the exposed rows",
        )?;
    }
    scene(&off, &u, &app, out, "02-wheel.png")?;
    chord(&u, Key::Control, "f");
    key(&u, "Café".into());
    expect(u.get_has_hits(), "Missing document highlights")?;
    wheel(-12.);
    reference()?;
    expect(
        app.borrow().clean_frame.is_none(),
        "Decorated pixels leaked into the clean scroll cache",
    )?;
    key(&u, Key::Escape.into());
    reference()?;
    wheel(-8.);
    reference()?;
    u.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
    u.window().set_size(LogicalSize::new(720., 500.));
    app.borrow_mut().paint(false);
    wheel(-4.);
    reference()?;
    expect(
        matches!(
            app.borrow().last_row_update,
            Some(ScrollPaint::Reused { repainted_rows: 5 })
        ),
        "125% DPI should move five physical rows for four aligned logical pixels",
    )?;
    wheel(-1.);
    reference()?;
    expect(
        matches!(app.borrow().last_row_update, Some(ScrollPaint::Full)),
        "A fractional physical row must not reuse stale antialiasing",
    )?;
    // Give the page focus the way a reader does, then check the normal key events.
    click(
        &u,
        u.get_page_origin_x() + 300.,
        u.get_page_origin_y() + 150.,
    );
    let limit = {
        let a = app.borrow();
        (a.scene.as_ref().unwrap().height - a.size.1).max(0)
    };
    expect(limit > 50, "Expected a long fixture document")?;
    key(&u, Key::End.into());
    expect(
        app.borrow().browser.active().scroll == limit,
        "End did not reach last document pixel",
    )?;
    reference()?;
    key(&u, Key::Home.into());
    expect(
        app.borrow().browser.active().scroll == 0,
        "Home did not reach document start",
    )?;
    reference()?;
    chord(&u, Key::Control, SharedString::from(Key::End).as_str());
    expect(
        app.borrow().browser.active().scroll == limit,
        "Ctrl+End did not reach document end",
    )?;
    chord(&u, Key::Control, "l");
    key(&u, "hapter.htm".into());
    key(&u, Key::Home.into());
    key(&u, "c".into());
    key(&u, Key::End.into());
    key(&u, "l".into());
    expect(
        u.get_address() == "chapter.html" && app.borrow().browser.active().scroll == limit,
        "Address Home/End changed document scroll or did not move the editing caret",
    )?;
    key(&u, Key::Return.into());
    reference()?;
    expect(
        u.get_window_title().contains("Chapter"),
        "Changed page did not replace the previous cached frame",
    )?;
    println!("PASS ordinary desktop wheel and keyboard: Home/End, address caret isolation, exposed rows, full independent repaint; edited Find overlay and local page navigation left no stale pixels.");
    Ok(())
}

/// Test independent page zoom using ordinary desktop shortcuts and pointer input.
/// The test checks responsive layout, chrome geometry, accessibility coordinates,
/// file navigation, and per-tab state; it never replaces the OS zoom setting.
pub fn reading_zoom(out: &Path) -> Result<(), String> {
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = tmp.path().join("reader.html");
    fs::write(&seed,"<title>Bookshop</title><style>body{margin:0;color:#253342}.wide{display:block}.small{display:none}@media (max-width:560px){.wide{display:none}.small{display:block}}main{padding:18px}a{font-size:20px}</style><main><h1>Bookshop</h1><p class=wide>Wide layout</p><p class=small>Narrow layout</p><p><a href='chapter.html'>The reading room</a></p><p>Open late.</p></main>").map_err(|e|e.to_string())?;
    fs::write(
        tmp.path().join("chapter.html"),
        "<title>Chapter</title><h1>Into the reading room</h1>",
    )
    .map_err(|e| e.to_string())?;
    let a = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &a);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(850., 580.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    a.borrow_mut().sync_views(true);
    scene(&off, &u, &a, out, "01-actual-size.png")?;
    let origin = (u.get_page_origin_x(), u.get_page_origin_y());
    let default_size = a.borrow().size;
    let visible = |phrase: &str| {
        a.borrow()
            .scene
            .as_ref()
            .is_some_and(|s| !s.find(phrase, 1).is_empty())
    };
    expect(
        visible("Wide layout") && !visible("Narrow layout"),
        "Fixture should have a wide layout at 100%",
    )?;
    for _ in 0..3 {
        chord(&u, Key::Control, "+");
    }
    expect(
        a.borrow().zoom.percent(a.borrow().browser.active().id) == 150,
        "Ctrl++ did not reach 150%",
    )?;
    scene(&off, &u, &a, out, "02-reflow-150.png")?;
    expect(
        origin == (u.get_page_origin_x(), u.get_page_origin_y())
            && a.borrow().size.0 < default_size.0
            && !visible("Wide layout")
            && visible("Narrow layout"),
        "Zoom stretched the chrome or bitmap instead of reflowing the document",
    )?;
    let target = u
        .get_page_semantics()
        .iter()
        .find(|e| e.name.as_str() == "The reading room" && e.actionable)
        .ok_or("Missing readable link")?;
    // Use compositor/logical coordinates from the real a11y target, not engine hit geometry.
    click(
        &u,
        origin.0 + target.left as f32 + (target.w as f32 / 2.),
        origin.1 + target.top as f32 + (target.h as f32 / 2.),
    );
    expect(
        u.get_window_title().contains("Chapter"),
        "Zoomed native target geometry did not match the actual link hit",
    )?;
    chord(&u, Key::Control, "t");
    chord(&u, Key::Control, "l");
    key(&u, "reader.html".into());
    key(&u, Key::Return.into());
    expect(
        a.borrow().zoom.percent(a.borrow().browser.active().id) == 100 && visible("Wide layout"),
        "New tab inherited another tab's reading zoom",
    )?;
    chord(
        &u,
        Key::Control,
        slint::SharedString::from(Key::Tab).as_str(),
    );
    expect(
        a.borrow().zoom.percent(a.borrow().browser.active().id) == 150,
        "Switching back lost the first tab's zoom",
    )?;
    chord(
        &u,
        Key::Alt,
        slint::SharedString::from(Key::LeftArrow).as_str(),
    );
    chord(&u, Key::Control, "0");
    expect(
        a.borrow().size == default_size && visible("Wide layout"),
        "Reset did not restore the original article and its layout",
    )?;
    for _ in 0..12 {
        chord(&u, Key::Control, "-");
    }
    expect(
        a.borrow().zoom.percent(a.borrow().browser.active().id) == 75,
        "Could not clamp zoom at the lower bound",
    )?;
    for _ in 0..14 {
        chord(&u, Key::Control, "=");
    }
    expect(
        a.borrow().zoom.percent(a.borrow().browser.active().id) == 200,
        "Could not clamp zoom at the upper bound",
    )?;
    chord(&u, Key::Meta, "0");
    expect(
        a.borrow().zoom.percent(a.borrow().browser.active().id) == 100,
        "Meta+0 did not reset page zoom",
    )?;
    println!("PASS page zoom: actual Ctrl/Meta shortcuts, responsive reflow with unchanged toolbar, real link clicked through the scaled target, independent tab zoom, reset and both limits.");
    Ok(())
}

/// Use the actual address field, focus/keyboard, and clickable native components.
pub(super) fn tictactoe(out: &Path) -> Result<(), String> {
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let seed = dir.path().join("notes.html");
    fs::write(
        &seed,
        "<title>Local notes</title><p>Fixture route, not the game.</p>",
    )
    .map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let a = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    wire(&u, &a);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(850., 600.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    a.borrow_mut().sync_views(true);
    let enter = |address: &str| {
        chord(&u, Key::Control, "l");
        for ch in address.chars() {
            key(&u, ch.to_string().into());
        }
        key(&u, Key::Return.into());
    };
    let cell = |i| -> GameSquare {
        u.get_game_squares()
            .row_data(i)
            .expect("one row for each of the nine cells")
    };
    let marks = || -> Vec<String> { (0..9).map(|i| cell(i).mark.to_string()).collect() };
    let press = |i: usize| {
        let step = u.get_game_step();
        click(
            &u,
            u.get_game_left() + step * ((i % 3) as f32 + 0.45),
            u.get_game_top() + step * ((i / 3) as f32 + 0.45),
        );
    };
    enter(model::TIC_TAC_TOE);
    expect(
        u.get_game_visible()
            && !u.get_missing_file()
            && !u.get_is_new()
            && !u.get_address_focused()
            && u.get_window_title() == "Tic-tac-toe | Katakage"
            && u.get_address() == model::TIC_TAC_TOE
            && u.get_game_status() == "Your turn (X)"
            && marks().iter().all(String::is_empty),
        "typing the internal address did not open a fresh game",
    )?;
    expect(
        a.borrow().view.is_none()
            && a.borrow().browser.active().place().path().is_none()
            && u.get_page_semantics().row_count() == 0
            && cell(2).label == "Row 1, column 3: empty",
        "game leaked a file or document accessibility surface",
    )?;
    let first = a.borrow().browser.active().id;
    scene(&off, &u, &a, out, "01-ready.png")?;
    key(&u, Key::RightArrow.into());
    key(&u, Key::Return.into());
    let first_board = marks();
    expect(
        cell(5).mark == "X"
            && !cell(5).playable
            && first_board.iter().filter(|v| *v == "O").count() == 1
            && cell(5).label == "Row 2, column 3: your X",
        "keyboard did not select a cell or bot did not reply",
    )?;
    press(5);
    expect(
        marks() == first_board,
        "a filled cell changed after clicking again",
    )?;
    chord(&u, Key::Alt, SharedString::from(Key::LeftArrow).as_str());
    expect(
        !u.get_game_visible() && u.get_window_title() == "Local notes | Katakage",
        "Alt+Left did not restore the former local page",
    )?;
    chord(&u, Key::Alt, SharedString::from(Key::RightArrow).as_str());
    expect(
        u.get_game_visible() && marks() == first_board,
        "forward did not restore the same game",
    )?;

    chord(&u, Key::Control, "t");
    enter(model::TIC_TAC_TOE);
    expect(
        a.borrow().browser.active().id != first && marks().iter().all(String::is_empty),
        "a new tab inherited another tab's game",
    )?;
    press(0);
    expect(
        cell(0).mark == "X" && marks().iter().filter(|v| *v == "O").count() == 1,
        "pointer did not select the desired square",
    )?;
    chord(&u, Key::Control, SharedString::from(Key::Tab).as_str());
    expect(
        a.borrow().browser.active().id == first && marks() == first_board,
        "cycling tabs failed to restore the prior board",
    )?;

    for _ in 0..5 {
        if let Some(i) = (0..9).find(|&i| cell(i).playable) {
            press(i);
        }
    }
    expect(
        u.get_game_finished()
            && matches!(u.get_game_status().as_str(), "Katakage wins" | "Draw")
            && (0..9).all(|i| !cell(i).playable),
        "finished board still accepts input",
    )?;
    if u.get_game_status() == "Katakage wins" {
        expect(
            (0..9).filter(|&i| cell(i).winning).count() == 3,
            "winning squares not marked",
        )?;
    }
    scene(&off, &u, &a, out, "02-result.png")?;
    let (rx, ry) = (u.get_game_restart_x(), u.get_game_restart_y());
    click(&u, rx, ry);
    expect(!u.get_game_finished() && marks().iter().all(String::is_empty),
        &format!("New game click at {rx},{ry} did not reset a finished board: status={} panel={} board={:?}",
            u.get_game_status(), u.get_panel(), marks()))?;
    key(&u, Key::Return.into());
    expect(
        cell(4).mark == "X",
        "restart did not return keyboard focus to the middle square",
    )?;
    // Repeating the same center opening after New game should show different
    // equally optimal corners through the real keyboard and button callbacks.
    let mut replies = std::collections::BTreeSet::new();
    for _ in 0..4 {
        let o = (0..9)
            .find(|&i| cell(i).mark == "O")
            .ok_or("missing replay response")?;
        expect(
            [0, 2, 6, 8].contains(&o),
            "replay chose a losing first response to center",
        )?;
        replies.insert(o);
        click(&u, u.get_game_restart_x(), u.get_game_restart_y());
        key(&u, Key::Return.into());
    }
    expect(
        replies.len() == 4,
        "four new games repeated the same equivalent opening corners",
    )?;

    u.window().set_size(LogicalSize::new(350., 320.));
    let frame_end_x = u.get_page_origin_x() + u.get_viewport_width();
    let frame_end_y = u.get_page_origin_y() + u.get_viewport_height();
    expect(
        u.get_game_left() >= u.get_page_origin_x()
            && u.get_game_top() >= u.get_page_origin_y()
            && u.get_game_left() + 3. * u.get_game_step() <= frame_end_x
            && u.get_game_restart_y() + 15. <= frame_end_y + 0.5
            && u.get_game_step() >= 35.,
        "minimum-size board or New game button clips",
    )?;
    click(&u, u.get_game_restart_x(), u.get_game_restart_y());
    press(8);
    expect(
        cell(8).mark == "X",
        "minimum-size bottom-right square is not clickable",
    )?;
    scene(&off, &u, &a, out, "03-compact.png")?;

    u.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
    u.window().set_size(LogicalSize::new(390., 460.));
    scene(&off, &u, &a, out, "04-compact-125.png")?;
    key(&u, Key::Tab.into());
    key(&u, " ".into());
    expect(
        marks().iter().all(String::is_empty),
        "Tab and Space did not activate New game",
    )?;
    press(8);
    let same_number = a.borrow().browser.active().id;
    let other = dir.path().join("second-folder");
    fs::create_dir(&other).map_err(|e| e.to_string())?;
    {
        let mut a = a.borrow_mut();
        // Prepopulate the UI marker solely to test scope disposal. This does
        // not simulate, override or claim any operating-system observation.
        a.offline_games.insert(same_number);
        a.choose_root(&other)?;
    }
    enter(model::TIC_TAC_TOE);
    expect(
        a.borrow().browser.active().id == same_number
            && marks().iter().all(String::is_empty)
            && !u.get_game_opened_offline(),
        "a freshly selected folder inherited the game or offline indicator from a reused tab ID",
    )?;
    press(0);
    chord(&u, Key::Control, "w");
    expect(
        !u.get_game_visible() && a.borrow().games.is_empty() && a.borrow().offline_games.is_empty(),
        "closing the final game tab retained transient state",
    )?;
    // A complete, independently worked-out drawing line in a fresh first
    // round: use the actual squares, not the Game API or a constructed board.
    enter(model::TIC_TAC_TOE);
    for human in [4usize, 2, 3, 8, 7] {
        expect(
            cell(human).playable,
            "a square in the drawing line was not playable",
        )?;
        press(human);
    }
    expect(
        u.get_game_finished()
            && u.get_game_status() == "Draw"
            && (0..9).all(|i| !cell(i).playable && !cell(i).winning && !cell(i).mark.is_empty()),
        "a completed human draw did not disable all nine squares or incorrectly showed a winner",
    )?;
    let drawn = marks();
    press(0);
    key(&u, Key::Return.into());
    expect(
        marks() == drawn && u.get_game_status() == "Draw",
        "playing again on a completed draw altered the board",
    )?;
    scene(&off, &u, &a, out, "05-draw.png")?;
    let drawn_tab = a.borrow().browser.active().id;
    let mut separate = vec![(drawn_tab, drawn.clone())];
    for human in [0usize, 2, 4, 8] {
        chord(&u, Key::Control, "t");
        enter(model::TIC_TAC_TOE);
        expect(
            marks().iter().all(String::is_empty) && !u.get_game_opened_offline(),
            "a newly opened tab inherited another tab's game",
        )?;
        press(human);
        separate.push((a.borrow().browser.active().id, marks()));
    }
    expect(
        a.borrow().games.len() == 5,
        "incorrect number of transient independent boards",
    )?;
    while separate.len() > 1 {
        let closed = separate.pop().unwrap().0;
        chord(&u, Key::Control, "w");
        let (expected, board) = separate.last().unwrap();
        expect(
            a.borrow().browser.active().id == *expected
                && marks() == *board
                && !a.borrow().games.contains_key(&closed)
                && a.borrow().games.len() == separate.len(),
            "closing an active game changed another board or retained a closed tab's state",
        )?;
    }
    expect(
        u.get_game_status() == "Draw" && a.borrow().browser.active().id == drawn_tab,
        "the original completed round was lost after closing four distinct games",
    )?;

    println!("PASS native tic-tac-toe route with actual address, keyboard, click, tab history, independent rounds, complete drawn game, restart and scope cleanup. Software backend; no OS connection evidence.");
    Ok(())
}

/// Exercise the generated screen-reader nodes and live default actions.
#[cfg(test)]
#[test]
fn game_squares_are_live_accessible_buttons() {
    use i_slint_core::accessibility::{
        accessible_descendents, AccessibilityAction, AccessibleStringProperty as Attr,
    };
    use i_slint_core::item_tree::ItemRc;
    use i_slint_core::items::AccessibleRole;
    use i_slint_core::window::WindowInner;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let seed = tmp.path().join("notes.html");
    fs::write(&seed, "<title>Notes</title>").unwrap();
    let u = ShellWindow::new().unwrap();
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true).unwrap()));
    wire(&u, &app);
    u.show().unwrap();
    u.window().set_size(LogicalSize::new(350., 320.));
    app.borrow_mut().open_tictactoe();
    scene(&off, &u, &app, tmp.path(), "accessible-board.png").unwrap();
    let nodes = || {
        let mut pending = vec![ItemRc::new(
            WindowInner::from_pub(u.window()).component(),
            0,
        )];
        let mut named = Vec::new();
        while let Some(node) = pending.pop() {
            if !node.is_visible() {
                continue;
            }
            pending.extend(accessible_descendents(&node));
            if let Some(label) = node.accessible_string_property(Attr::Label) {
                named.push((label.to_string(), node));
            }
        }
        named
    };
    let initial = nodes();
    let squares = initial
        .iter()
        .filter(|(label, _)| label.starts_with("Row "))
        .collect::<Vec<_>>();
    assert_eq!(squares.len(), 9);
    for (_, node) in squares {
        assert_eq!(node.accessible_role(), AccessibleRole::Button);
        assert_eq!(
            node.accessible_string_property(Attr::Enabled).unwrap(),
            "true"
        );
        let bounds = node.geometry();
        assert!(bounds.size.width > 30. && bounds.size.height > 30.);
    }
    assert!(initial
        .iter()
        .any(|(l, n)| l == "Tic-tac-toe board" && n.accessible_role() == AccessibleRole::Groupbox));
    assert!(initial
        .iter()
        .any(|(l, n)| l == "Your turn (X)" && n.accessible_role() == AccessibleRole::Text));
    let first = &initial
        .iter()
        .find(|(l, _)| l == "Row 1, column 1: empty")
        .unwrap()
        .1;
    first.accessible_action(&AccessibilityAction::Default);
    assert_eq!(u.get_game_squares().row_data(0).unwrap().mark, "X");
    let played = nodes();
    let claimed = &played
        .iter()
        .find(|(l, _)| l == "Row 1, column 1: your X")
        .unwrap()
        .1;
    assert_eq!(
        claimed.accessible_string_property(Attr::Enabled).unwrap(),
        "false"
    );
    let occupied = (0..9)
        .filter(|&i| !u.get_game_squares().row_data(i).unwrap().mark.is_empty())
        .count();
    claimed.accessible_action(&AccessibilityAction::Default);
    assert_eq!(
        (0..9)
            .filter(|&i| !u.get_game_squares().row_data(i).unwrap().mark.is_empty())
            .count(),
        occupied
    );
    let last = &played
        .iter()
        .find(|(l, _)| l.ends_with(": Katakage O"))
        .unwrap()
        .1;
    assert_eq!(
        last.accessible_string_property(Attr::Description).unwrap(),
        "Katakage's last move."
    );
    // Continue an actual losing line with accessible default actions only.
    // 0,1,3 for the human lets O complete the opposite diagonal.
    for label in ["Row 1, column 2: empty", "Row 2, column 1: empty"] {
        let current = nodes();
        current
            .iter()
            .find(|(l, _)| l == label)
            .unwrap()
            .1
            .accessible_action(&AccessibilityAction::Default);
    }
    assert_eq!(u.get_game_status(), "Katakage wins");
    let completed = nodes();
    let spoken: Vec<_> = completed
        .iter()
        .filter(|(l, _)| l.starts_with("Row "))
        .filter_map(|(_, n)| n.accessible_string_property(Attr::Description))
        .collect();
    assert_eq!(
        spoken
            .iter()
            .filter(|s| s.contains("Winning line."))
            .count(),
        3
    );
    assert_eq!(
        spoken.iter().filter(|s| s.contains("last move.")).count(),
        1
    );
    let restart = &played
        .iter()
        .find(|(l, n)| l == "New game" && n.accessible_role() == AccessibleRole::Button)
        .unwrap()
        .1;
    restart.accessible_action(&AccessibilityAction::Default);
    assert!((0..9).all(|i| u.get_game_squares().row_data(i).unwrap().mark.is_empty()));
    app.borrow_mut().nav(model::NEW, false);
    assert!(nodes()
        .iter()
        .all(|(l, _)| !l.starts_with("Row ") && l != "New game"));
}
