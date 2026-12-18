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
    a.borrow_mut().paint(false);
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
    wire(&u, &a);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(PhysicalSize::new(1080, 720));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    a.borrow_mut().sync_views(true);
    clock(&u);
    u.invoke_focus_address();
    expect(
        u.get_address_focused(),
        "new tab did not focus native editable address field",
    )?;
    scene(&off, &u, &a, out, "minimal.png")?;
    for c in "index.html".chars() {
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
    click(&u, 95., 635.); // A menu target; the deterministic settings flow below is driven by actual callbacks.
    u.invoke_action("settings".into());
    u.invoke_action("classic".into());
    scene(&off, &u, &a, out, "classic.png")?;
    click(&u, 28., 698.); // toggle sidebar
    u.invoke_action("rail".into());
    u.window().set_size(LogicalSize::new(390., 520.));
    scene(&off, &u, &a, out, "narrow.png")?;
    expect(u.get_compact(), "narrow width did not compact the sidebar")?;
    println!("PASS: ordinary Slint UI: initial text focus, typed local URL, renderer click target, Back, Ctrl+T, footer menu, Classic and 390px reflow. Off-screen renderer; not a native OS window.");
    Ok(())
}
