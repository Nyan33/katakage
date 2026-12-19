//! Acceptance through the same address field, links, history and paint used
//! in the browser. The native mode shows only a disposable hosted test window.
use super::*;
use std::time::Instant;

const FIRST: &str = "/articles/katakage.html";
const SECOND: &str = "/articles/second.html";
const HEADING: &str = "Reading Lab: Lunar Cartography";
const LOCAL: &str = "Separate local fixture text";
const HOLD: Duration = Duration::from_millis(1350);

fn enter(u: &ShellWindow, s: &str) -> Result<(), String> {
    chord(
        u,
        if cfg!(target_os = "macos") {
            Key::Meta
        } else {
            Key::Control
        },
        "l",
    );
    expect(
        u.get_address_focused(),
        "the normal address field did not receive focus",
    )?;
    for c in s.chars() {
        key(u, c.to_string().into());
    }
    key(u, Key::Return.into());
    Ok(())
}
fn native_back(u: &ShellWindow, forward: bool) {
    // These are the real toolbar buttons in the compact default rail.
    let x = if forward { 116. } else { 82. };
    let y = if u.get_custom_window_chrome() {
        42.
    } else {
        28.
    };
    click(u, x, y);
}
fn click_label(u: &ShellWindow, a: &Rc<RefCell<App>>, name: &str) -> Result<(), String> {
    let (x, y) = {
        let b = a.borrow();
        let s = b.scene.as_ref().ok_or("no article scene")?;
        let r = s
            .find(name, 1)
            .first()
            .ok_or_else(|| format!("No link layout for {name}"))?
            .bounds[0];
        let x = r.x + r.w / 2;
        let y = r.y + r.h / 2;
        expect(
            s.hit(x, y).is_some(),
            "text was displayed without a clickable hyperlink",
        )?;
        (
            u.get_page_origin_x() + x as f32,
            u.get_page_origin_y() + (y - b.browser.active().scroll) as f32,
        )
    };
    click(u, x, y);
    Ok(())
}
fn page(u: &ShellWindow, a: &Rc<RefCell<App>>, url: &str, phrase: &str) -> Result<(), String> {
    let a = a.borrow();
    expect(
        a.browser.active().address() == url && u.get_address().as_str() == url,
        &format!("loaded view/address did not agree on the verified fixture URL: {url}"),
    )?;
    let v = a.view.as_ref().ok_or("there is no mounted lab article")?;
    expect(
        v.local_path().is_none() && v.local_root().is_none() && !u.get_game_visible(),
        "HTTPS page gained local authority or incorrectly opened the offline game",
    )?;
    let s = a.scene.as_ref().ok_or("web article has no scene")?;
    expect(
        !s.find(phrase, 1).is_empty() && s.find(LOCAL, 1).is_empty(),
        &format!("first-party text renderer did not paint only the HTTPS article: {phrase}"),
    )
}
fn pixels(out: &Path) -> Result<(), String> {
    let px = image::open(out).map_err(|e| e.to_string())?.to_rgb8();
    for color in [[25, 54, 83], [51, 173, 116]] {
        expect(px.pixels().filter(|v| v.0 == color).count() > 350,
            "separate external CSS background and PNG illustration were not visible in the actual frame")?;
    }
    Ok(())
}

struct Flow {
    phase: u8,
    began: Instant,
    hold: Instant,
    origin: String,
    certificate_fail: bool,
    tabs_before: usize,
    old_tab: model::Id,
}
impl Flow {
    fn new(port: u16, certificate_fail: bool) -> Self {
        Self {
            phase: 0,
            began: Instant::now(),
            hold: Instant::now(),
            origin: format!("https://localhost:{port}"),
            certificate_fail,
            tabs_before: 0,
            old_tab: 0,
        }
    }
    fn tick(
        &mut self,
        u: &ShellWindow,
        app: &Rc<RefCell<App>>,
        profile: &Profile,
        out: &Path,
        mut frame: impl FnMut(&str) -> Result<(), String>,
    ) -> Result<bool, String> {
        if self.began.elapsed() > Duration::from_secs(30) {
            let b = app.borrow();
            return Err(format!(
                "HTTPS UI phase {} timed out: size {:?}, scale {}, visible {}, pending {}, notice {:?}.",
                self.phase, u.window().size(), u.window().scale_factor(), u.window().is_visible(),
                b.https_pending(), b.notice
            ));
        }
        let first = format!("{}{}", self.origin, FIRST);
        let second = format!("{}{}", self.origin, SECOND);
        if self.phase > 0 && self.phase != 16 && app.borrow().https_pending() {
            return Ok(false);
        }
        if self.certificate_fail && self.phase == 1 {
            let a = app.borrow();
            expect(
                a.browser.active().place() == &model::Place::New
                    && a.view.is_none()
                    && a.notice.contains("Secure connection")
                    && u.get_address().is_empty(),
                "TLS failure did not leave the original tab with a clear error",
            )?;
            fs::write(
                out.join("certificate-rejected.json"),
                r#"{"rejected":true,"entry":"real address field","new_tab_unchanged":true}"#,
            )
            .map_err(|e| e.to_string())?;
            println!("PASS bad certificate: rejected before mounting any document; browser displayed secure-connection error.");
            return Ok(true);
        }
        let note = || app.borrow().notice.clone();
        let kept = || {
            let a = app.borrow();
            expect(a.browser.active().address() == first
                && u.get_address().as_str() == first
                && a.browser.active().can_back() && a.browser.active().can_forward()
                && !u.get_game_visible()
                && a.scene.as_ref().is_some_and(|s| !s.find(HEADING, 1).is_empty() && s.find(LOCAL,1).is_empty()),
                "failed link corrupted history, changed the current article, or read a local document")
        };
        match self.phase {
            0 => {
                // Some hosted macOS desktops constrain an initial native
                // size to the visible monitor work area. This test needs a
                // real readable viewport, not a particular rectangle.
                let size = u.window().size().to_logical(u.window().scale_factor());
                if !u.window().is_visible() || size.width < 750. || size.height < 550. {
                    return Ok(false);
                }
                expect(app.borrow().https_enabled(), "missing explicit lab session")?;
                enter(u, &format!("{}/start", self.origin))?;
                expect(
                    app.borrow().https_pending(),
                    "ordinary address field did not start a TLS request",
                )?;
            }
            1 => {
                page(u, app, &first, HEADING)?;
                expect(
                    note().contains("Some test resources were skipped"),
                    "denied assets were not reported",
                )?;
                frame("01-article.png")?;
                pixels(&out.join("01-article.png"))?;
                click_label(u, app, "Jump to source note")?;
                expect(
                    !app.borrow().https_pending(),
                    "fragment navigation made a network request",
                )?;
                page(u, app, &format!("{first}#source-note"), "Source note")?;
                native_back(u, false);
                page(u, app, &first, HEADING)?;
                click_label(u, app, "Read the second article")?;
                expect(
                    app.borrow().https_pending(),
                    "clicking relative article did not initiate request",
                )?;
            }
            2 => {
                page(u, app, &second, "Inland contour lines")?;
                frame("02-relative-link.png")?;
                native_back(u, false);
            }
            3 => {
                page(u, app, &first, HEADING)?;
                expect(
                    u.get_forward_enabled(),
                    "Back did not update proper Forward availability",
                )?;
                native_back(u, true);
            }
            4 => {
                page(u, app, &second, "Inland contour lines")?;
                native_back(u, false);
            }
            5 => {
                page(u, app, &first, HEADING)?;
                self.tabs_before = app.borrow().browser.tabs.len();
                click_label(u, app, "Open an unavailable title")?;
            }
            6 => {
                kept()?;
                expect(
                    note().contains("HTTP 404"),
                    "missing article did not show the actual server error",
                )?;
                frame("03-article-missing-link.png")?;
                click_label(u, app, "Open local browser document")?;
            }
            7 => {
                kept()?;
                expect(
                    note().contains("approved HTTPS"),
                    "web link reached a local browser route",
                )?;
                click_label(u, app, "Open local file URL")?;
            }
            8 => {
                kept()?;
                expect(
                    note().contains("approved HTTPS"),
                    "web link reached a file URL",
                )?;
                click_label(u, app, "Open other HTTPS origin")?;
            }
            9 => {
                kept()?;
                expect(
                    note().contains("approved HTTPS"),
                    "direct foreign link was not blocked",
                )?;
                click_label(u, app, "Follow cross-origin redirect")?;
            }
            10 => {
                kept()?;
                expect(
                    note().contains("approved HTTPS"),
                    "cross-origin redirect was followed",
                )?;
                click_label(u, app, "Follow HTTP redirect")?;
            }
            11 => {
                kept()?;
                expect(
                    note().contains("approved HTTPS"),
                    "HTTP downgrade was followed",
                )?;
                expect(
                    app.borrow().browser.tabs.len() == self.tabs_before,
                    "errors unexpectedly opened other tabs",
                )?;
                enter(
                    u,
                    &format!(
                        "http://localhost:{}/plain",
                        self.origin.rsplit(':').next().unwrap()
                    ),
                )?;
                expect(
                    !app.borrow().https_pending()
                        && u.get_address().as_str() == first
                        && note().contains("explicit HTTPS"),
                    "attempted typed scheme remained above the displayed article",
                )?;
                enter(u, &format!("{}/articles/notes.html", self.origin))?;
                expect(
                    app.borrow().https_pending() && u.get_address().as_str() == first,
                    "pending typed URL replaced the address of the last verified document",
                )?;
            }
            12 => {
                kept()?;
                expect(
                    note().contains("HTTP 404") && u.get_address().as_str() == first,
                    "failed typed HTTPS URL replaced the current article's address",
                )?;
                enter(u, &format!("{}/unsupported", self.origin))?;
                expect(
                    app.borrow().https_pending(),
                    "wrong-content-type fixture did not start",
                )?;
            }
            13 => {
                kept()?;
                expect(
                    note().contains("supported UTF-8 HTML"),
                    "non-HTML response was rendered",
                )?;
                enter(u, &format!("{}/oversize", self.origin))?;
                expect(
                    app.borrow().https_pending(),
                    "oversize fixture did not start",
                )?;
            }
            14 => {
                kept()?;
                expect(
                    note().contains("page size limit"),
                    "oversized article was not refused",
                )?;
                key(u, Key::F5.into());
                expect(
                    app.borrow().https_pending(),
                    "real Reload action did not request the lab article again",
                )?;
            }
            15 => {
                page(u, app, &first, HEADING)?;
                let saved =
                    serde_json::to_string(&profile.read()?.ok_or("missing disposable profile")?)
                        .map_err(|e| e.to_string())?;
                expect(
                    !saved.contains("localhost:") && !saved.contains("Lunar Cartography"),
                    "remote URL or title leaked into the local profile",
                )?;
                self.old_tab = app.borrow().browser.active().id;
                enter(u, &format!("{}/slow", self.origin))?;
                expect(
                    app.borrow().https_pending(),
                    "slow fixture was not enqueued",
                )?;
                self.hold = Instant::now() + Duration::from_millis(240);
            }
            16 => {
                if Instant::now() < self.hold {
                    return Ok(false);
                }
                expect(
                    app.borrow().https_pending(),
                    "the slow real response did not remain pending during ordinary input",
                )?;
                chord(u, Key::Control, "t");
                {
                    let b = app.borrow();
                    expect(
                        b.browser.active().id != self.old_tab
                            && b.browser.active().place() == &model::Place::New
                            && b.view.is_none(),
                        "opening another tab must not wait for or reuse the outstanding document",
                    )?;
                }
                enter(u, &second)?;
                expect(
                    app.borrow().https_pending(),
                    "replacement tab did not submit the new approved HTTPS address",
                )?;
                self.hold = Instant::now() + HOLD;
            }
            17 => {
                if Instant::now() < self.hold {
                    return Ok(false);
                }
                page(u, app, &second, "Inland contour lines")?;
                expect(
                    app.borrow().browser.active().id != self.old_tab,
                    "the completed replacement belonged to the wrong tab",
                )?;
                chord(u, Key::Control, "w");
            }
            18 => {
                page(u, app, &first, HEADING)?;
                enter(u, "notes.html")?;
            }
            _ => {
                let b = app.borrow();
                expect(b.view.as_ref().and_then(|v| v.local_path()).is_some()
                    && b.scene.as_ref().is_some_and(|s| !s.find(LOCAL, 1).is_empty()),
                    "an explicit user-entered local file no longer works independently of the lab's web pages")?;
                println!("PASS same component: HTTPS address, in-page fragment and relative link, Back and Forward clicks, Reload, origin/format/size errors, intact history, no persistent web title or URL, canceled in-flight request.");
                return Ok(true);
            }
        }
        self.phase += 1;
        Ok(false)
    }
}
pub(crate) fn run(
    port: u16,
    ca: &Path,
    out: &Path,
    native: bool,
    wrong_cert: bool,
) -> Result<(), String> {
    if out.exists()
        && fs::read_dir(out)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("Use a fresh output directory for HTTPS verification.".into());
    }
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let profile = Profile(scratch.path().join("disposable-https-profile"));
    let seed = scratch.path().join("notes.html");
    fs::write(
        &seed,
        format!("<title>Separate Local Fixture</title><p>{LOCAL}</p>"),
    )
    .map_err(|e| e.to_string())?;
    let mut flow = Flow::new(port, wrong_cert);
    if native {
        let (u, a) = crate::open_native(&seed, Some(profile.clone()), false)?;
        crate::lab_session::configure(&a, port, ca)?;
        let weak = u.as_weak();
        let od = out.to_owned();
        let result = Rc::new(RefCell::new(None::<Result<(), String>>));
        let result2 = result.clone();
        let timer = Timer::default();
        let requested_size = std::cell::Cell::new(false);
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(90),
            move || {
                let Some(u) = weak.upgrade() else { return };
                if !requested_size.replace(true) {
                    u.window().set_size(LogicalSize::new(900., 620.));
                    return;
                }
                match flow.tick(&u, &a, &profile, &od, |file| {
                    crate::native_probe::snapshot(&u, &od, file).map(|_| ())
                }) {
                    Ok(false) => {}
                    result => {
                        *result2.borrow_mut() = Some(result.map(|_| ()));
                        let _ = slint::quit_event_loop();
                    }
                }
            },
        );
        u.run().map_err(|e| e.to_string())?;
        let outcome = result
            .borrow_mut()
            .take()
            .ok_or("The native HTTPS fixture window closed before verification")?;
        outcome
    } else {
        let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Offscreen(off.clone())))
            .map_err(|e| e.to_string())?;
        let u = ShellWindow::new().map_err(|e| e.to_string())?;
        let a = Rc::new(RefCell::new(App::new(&u, &seed, false)?));
        a.borrow_mut().bind_profile(profile.clone(), false);
        wire(&u, &a);
        u.show().map_err(|e| e.to_string())?;
        u.window().set_size(LogicalSize::new(900., 620.));
        u.window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        crate::lab_session::configure(&a, port, ca)?;
        loop {
            slint::platform::update_timers_and_animations();
            if flow.tick(&u, &a, &profile, out, |f| scene(&off, &u, &a, out, f))? {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}
