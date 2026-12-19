//! Opt-in measurement from the real software UI. No display and no public networking.
use super::*;
use std::time::Instant;

fn tick_until(
    timeout: Duration,
    condition: impl Fn() -> Result<bool, String>,
) -> Result<(), String> {
    let end = Instant::now() + timeout;
    loop {
        slint::platform::update_timers_and_animations();
        if condition()? {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err("HTTPS benchmark checkpoint timed out".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn marker(out: &Path, label: &str, data: &[u8]) -> Result<(), String> {
    let tmp = out.join(format!("{label}.writing"));
    fs::write(&tmp, data)
        .and_then(|_| fs::rename(tmp, out.join(label)))
        .map_err(|e| e.to_string())
}
fn render(
    off: &MinimalSoftwareWindow,
    u: &ShellWindow,
    app: &Rc<RefCell<App>>,
    buf: &mut [Rgb8Pixel],
    article: bool,
) -> Result<(), String> {
    {
        let mut a = app.borrow_mut();
        a.new_tab_art();
        a.paint(false);
    }
    let size = u.window().size();
    u.window().request_redraw();
    let drawn = off.draw_if_needed(|r| {
        r.render(buf, size.width as usize);
    });
    expect(drawn, "No measured browser pixels were rendered")?;
    if article {
        for [r, g, b] in [[25, 54, 83], [51, 173, 116]] {
            let count = buf
                .iter()
                .filter(|px| [px.r, px.g, px.b] == [r, g, b])
                .count();
            expect(
                count > 350,
                "The measured frame lacked external CSS or the external image",
            )?;
        }
    }
    Ok(())
}
fn draft(u: &ShellWindow, address: &str) -> Result<(), String> {
    chord(u, Key::Control, "l");
    expect(
        u.get_address_focused(),
        "benchmark could not focus the actual address field",
    )?;
    for c in address.chars() {
        key(u, c.to_string().into());
    }
    Ok(())
}
fn arrived(u: &ShellWindow, app: &Rc<RefCell<App>>, url: &str, text: &str) -> Result<bool, String> {
    let a = app.borrow();
    if a.https_pending() {
        return Ok(false);
    }
    expect(
        u.get_address().as_str() == url && a.browser.active().address() == url,
        &format!("benchmark mounted the wrong address: {}", a.notice),
    )?;
    expect(
        a.scene
            .as_ref()
            .is_some_and(|s| !s.find(text, 1).is_empty())
            || a.view
                .as_ref()
                .and_then(|v| v.projected_text())
                .is_some_and(|s| s.contains(text)),
        "benchmark found no completed article text",
    )?;
    Ok(true)
}
fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
pub(crate) fn run(port: u16, ca: &Path, out: &Path) -> Result<(), String> {
    run_mode(port, ca, out, false)
}
#[cfg(target_os = "linux")]
pub(crate) fn run_isolated(port: u16, ca: &Path, out: &Path) -> Result<(), String> {
    run_mode(port, ca, out, true)
}
fn run_mode(port: u16, ca: &Path, out: &Path, isolated: bool) -> Result<(), String> {
    if !out.is_dir()
        || fs::read_dir(out)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("Benchmark needs a fresh, existing, empty result directory.".into());
    }
    let startup = Instant::now();
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let work = tempfile::tempdir().map_err(|e| e.to_string())?;
    let profile = Profile(work.path().join("test-only-profile"));
    let seed = profile.built_in()?;
    let ui = ShellWindow::new().map_err(|e| e.to_string())?;
    let a = Rc::new(RefCell::new(App::new(&ui, &seed, false)?));
    a.borrow_mut().bind_profile(profile, false);
    wire(&ui, &a);
    ui.show().map_err(|e| e.to_string())?;
    ui.window().set_size(LogicalSize::new(900., 620.));
    ui.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    #[cfg(target_os = "linux")]
    if isolated {
        crate::lab_session::configure_isolated(&a, port, ca)?;
    } else {
        crate::lab_session::configure(&a, port, ca)?;
    }
    #[cfg(not(target_os = "linux"))]
    crate::lab_session::configure(&a, port, ca)?;
    let size = ui.window().size();
    let mut px = vec![Rgb8Pixel::default(); size.width as usize * size.height as usize];
    render(&off, &ui, &a, &mut px, false)?;
    let internal_ready_ms = ms(startup);
    let idle_process = a.borrow().https_worker_memory();
    marker(out, "ready", b"rendered common shell")?;
    tick_until(Duration::from_secs(8), || Ok(out.join("open").is_file()))?;

    let origin = format!("https://localhost:{port}");
    let first = format!("{origin}/articles/katakage.html");
    let second = format!("{origin}/articles/second.html");
    let heading = "Reading Lab: Lunar Cartography";
    draft(&ui, &format!("{origin}/start"))?;
    let began = Instant::now();
    key(&ui, Key::Return.into());
    tick_until(Duration::from_secs(10), || {
        arrived(&ui, &a, &first, heading)
    })?;
    render(&off, &ui, &a, &mut px, true)?;
    let first_paint_ms = ms(began);
    let loaded_process = a.borrow().https_worker_memory();
    #[cfg(target_os = "linux")]
    let renderer_rss_at_first_paint = a.borrow().isolated_renderer_peak();
    #[cfg(not(target_os = "linux"))]
    let renderer_rss_at_first_paint: Option<usize> = None;
    marker(out, "first-paint", b"verified external CSS and PNG")?;
    tick_until(Duration::from_secs(8), || {
        Ok(out.join("continue").is_file())
    })?;

    let began = Instant::now();
    key(&ui, Key::F5.into());
    tick_until(Duration::from_secs(10), || {
        arrived(&ui, &a, &first, heading)
    })?;
    render(&off, &ui, &a, &mut px, true)?;
    let reload_paint_ms = ms(began);
    draft(&ui, &second)?;
    key(&ui, Key::Return.into());
    tick_until(Duration::from_secs(10), || {
        arrived(&ui, &a, &second, "Inland contour lines")
    })?;
    let began = Instant::now();
    chord(
        &ui,
        Key::Alt,
        slint::SharedString::from(Key::LeftArrow).as_str(),
    );
    let cached_back_input_ms = ms(began);
    let cached_back_prepared_in_background = a.borrow().https_pending();
    tick_until(Duration::from_secs(4), || arrived(&ui, &a, &first, heading))?;
    render(&off, &ui, &a, &mut px, true)?;
    let cached_back_paint_ms = ms(began);

    let original_tab = a.borrow().browser.active().id;
    draft(&ui, &format!("{origin}/benchmark-slow"))?;
    key(&ui, Key::Return.into());
    tick_until(Duration::from_secs(4), || {
        Ok(out.join("slow-in-flight").is_file())
    })?;
    expect(
        a.borrow().https_pending(),
        "Controlled test request no longer pending at cancellation",
    )?;
    let began = Instant::now();
    chord(&ui, Key::Control, "t");
    expect(
        ui.get_is_new() && a.borrow().browser.active().id != original_tab,
        "An in-flight fetch blocked the new-tab UI",
    )?;
    render(&off, &ui, &a, &mut px, false)?;
    let new_tab_paint_during_request_ms = ms(began);

    draft(&ui, &second)?;
    let began = Instant::now();
    key(&ui, Key::Return.into());
    tick_until(Duration::from_secs(10), || {
        arrived(&ui, &a, &second, "Inland contour lines")
    })?;
    render(&off, &ui, &a, &mut px, false)?;
    let next_network_paint_after_cancel_ms = ms(began);
    let watch = Instant::now();
    tick_until(Duration::from_secs(4), || {
        arrived(&ui, &a, &second, "Inland contour lines")?;
        Ok(out.join("slow-finished").is_file() && watch.elapsed() >= Duration::from_millis(20))
    })?;
    chord(&ui, Key::Control, "w");
    arrived(&ui, &a, &first, heading)?;
    expect(
        a.borrow().browser.active().id == original_tab,
        "late request changed the original tab identity",
    )?;
    let metrics = serde_json::json!({
        "isolated_linux_lane":isolated,
        "renderer_peak_rss_at_first_paint_bytes":renderer_rss_at_first_paint,
        "internal_init_and_first_shell_frame_ms":internal_ready_ms,
        "initial_article_css_image_paint_ms":first_paint_ms,
        "reload_article_css_image_paint_ms":reload_paint_ms,
        "cached_back_css_image_paint_ms":cached_back_paint_ms,
        "cached_back_navigation_callback_ms":cached_back_input_ms,
        "cached_back_layout_queued":cached_back_prepared_in_background,
        "new_tab_paint_during_request_ms":new_tab_paint_during_request_ms,
        "next_article_paint_after_confirmed_in_flight_cancel_ms":next_network_paint_after_cancel_ms,
        "physical_viewport":[size.width,size.height],
        "software_window":true,
        "origin_and_tabs_verified":true,
        "owned_network_process_memory": {
            "idle":idle_process,
            "after_first_render":loaded_process,
            "after_history_and_cancel":a.borrow().https_worker_memory(),
        },
    });
    let bytes = serde_json::to_vec_pretty(&metrics).map_err(|e| e.to_string())?;
    marker(out, "measured.json", &bytes)?;
    tick_until(Duration::from_secs(8), || Ok(out.join("exit").is_file()))?;
    let reaped = a.borrow_mut().close_https_service();
    expect(reaped, "Benchmark test network process was not reaped")
}
