//! Acceptance through the same address field, links, history and paint used
//! in the browser. The native mode shows only a disposable hosted test window.
use super::*;
use std::time::Instant;

const FIRST: &str = "/articles/katakage.html";
const SECOND: &str = "/articles/second.html";
const HEADING: &str = "Reading Lab: Lunar Cartography";
const LOCAL: &str = "Separate local fixture text";
const HOLD: Duration = Duration::from_millis(1350);

fn address_draft(u: &ShellWindow, s: &str) -> Result<(), String> {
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
    Ok(())
}
fn enter(u: &ShellWindow, s: &str) -> Result<(), String> {
    address_draft(u, s)?;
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
fn link_point(
    u: &ShellWindow,
    a: &Rc<RefCell<App>>,
    name: &str,
) -> Result<LogicalPosition, String> {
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
    Ok(LogicalPosition::new(x, y))
}
fn click_label(u: &ShellWindow, a: &Rc<RefCell<App>>, name: &str) -> Result<(), String> {
    let point = link_point(u, a, name)?;
    click(u, point.x, point.y);
    Ok(())
}
fn middle_label(u: &ShellWindow, a: &Rc<RefCell<App>>, name: &str) -> Result<(), String> {
    let point = link_point(u, a, name)?;
    u.window()
        .dispatch_event(WindowEvent::PointerMoved { position: point });
    u.window().dispatch_event(WindowEvent::PointerPressed {
        position: point,
        button: PointerEventButton::Middle,
    });
    u.window().dispatch_event(WindowEvent::PointerReleased {
        position: point,
        button: PointerEventButton::Middle,
    });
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
#[test]
fn compact_error_panel_owns_focus_and_provider_nodes() {
    use crate::{lab_error::ErrorPage, lab_transport::Error};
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
    fs::write(
        &seed,
        "<title>Notes</title><p><a href='#receipt'>Previous document link</a></p>",
    )
    .unwrap();
    let u = ShellWindow::new().unwrap();
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true).unwrap()));
    wire(&u, &app);
    u.show().unwrap();
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    u.window()
        .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.25 });
    u.window().set_size(LogicalSize::new(350., 320.));
    app.borrow_mut().nav("notes.html", false);
    scene(&off, &u, &app, tmp.path(), "previous.png").unwrap();
    let named = || {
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
            if let Some(n) = node.accessible_string_property(Attr::Label) {
                named.push((n.to_string(), node));
            }
        }
        named
    };
    assert!(named().iter().any(|(l, _)| l == "Previous document link"));
    let url = url::Url::parse("https://localhost:8449/article").unwrap();
    app.borrow_mut().show_https_error(
        ErrorPage::from_failure(
            Error::CertificateRejected(crate::lab_transport::CertIssue::UnknownIssuer),
            url.clone(),
            url.clone(),
        )
        .unwrap(),
        false,
    );
    scene(&off, &u, &app, tmp.path(), "compact-certificate.png").unwrap();
    let nodes = named();
    assert!(!nodes
        .iter()
        .any(|(l, _)| l == "Retry" || l == "Previous document link"));
    assert!(
        nodes
            .iter()
            .any(|(l, n)| l == "CONNECTION NOT TRUSTED"
                && n.accessible_role() == AccessibleRole::Text)
    );
    let details = &nodes.iter().find(|(l, _)| l == "Details").unwrap().1;
    assert_eq!(details.accessible_role(), AccessibleRole::Button);
    assert!(details.geometry().size.width > 84. && details.geometry().size.height > 32.);
    assert!(u.get_error_action_y() < 320. && u.get_error_details_x() < 350.);
    details.accessible_action(&AccessibilityAction::Default);
    assert!(u.get_error_expanded());
    drop(nodes);
    key(&u, Key::PageDown.into());
    let nodes = named();
    assert!(
        nodes
            .iter()
            .any(|(l, n)| l.contains("No HTTP request")
                && n.accessible_role() == AccessibleRole::Text)
    );
    let back = &nodes
        .iter()
        .find(|(l, _)| l == "Back to the previous page")
        .unwrap()
        .1;
    assert_eq!(back.accessible_role(), AccessibleRole::Button);
    back.accessible_action(&AccessibilityAction::Default);
    scene(&off, &u, &app, tmp.path(), "restored.png").unwrap();
    assert!(!u.get_error_visible());
    assert!(named().iter().any(|(l, _)| l == "Previous document link"));
}

fn pixels(out: &Path) -> Result<(), String> {
    let px = image::open(out).map_err(|e| e.to_string())?.to_rgb8();
    for color in [[25, 54, 83], [51, 173, 116]] {
        expect(px.pixels().filter(|v| v.0 == color).count() > 350,
            "separate external CSS background and PNG illustration were not visible in the actual frame")?;
    }
    Ok(())
}

#[derive(Copy, Clone, PartialEq, Eq)]
pub(crate) enum Scenario {
    Article,
    Certificate,
    Network,
    Timeout,
    Http,
    Dns(u16),
    #[cfg(target_os = "linux")]
    Isolated,
    #[cfg(target_os = "linux")]
    IsolatedCertificate,
    Large,
    Disabled,
}

fn error_visible(u: &ShellWindow, at: &str, state: &str, retry: bool) -> Result<(), String> {
    expect(
        u.get_error_visible()
            && !u.get_connection_info_visible()
            && u.get_error_address().as_str() == at
            && u.get_address().as_str() == at
            && u.get_error_state().as_str() == state
            && u.get_error_can_retry() == retry
            && u.get_back_enabled()
            && !u.get_forward_enabled(),
        &format!(
            "Browser-owned error did not match address/state: {state}, actual {:?} at {:?}.",
            u.get_error_state(),
            u.get_address()
        ),
    )
}
fn error_details(u: &ShellWindow) {
    click(u, u.get_error_details_x(), u.get_error_action_y());
}
fn error_back(u: &ShellWindow) {
    click(u, u.get_error_back_x(), u.get_error_action_y());
}
fn open_editorial_container(u: &ShellWindow) -> Result<(), String> {
    let win = u.window().size().to_logical(u.window().scale_factor());
    expect(
        win.width >= 730.,
        "the real container control is not visible at the test width",
    )?;
    click(u, win.width - 80., u.get_address_top() + 19.);
    expect(
        u.get_panel() == "containers",
        "did not open the actual container selector",
    )?;
    let rows = u.get_menu_items();
    expect(
        rows.row_count() == 2 && rows.row_data(1).is_some_and(|row| row.title == "Editorial"),
        "unexpected fixture container rows",
    )?;
    let panel_height = (66.0f32 + 2. * 36. + 55. + 41.).min(win.height - 18.);
    let top = (win.height - panel_height - 10.).max(8.);
    click(u, 110., top + 47. + 54. + 38. + 36. + 17.);
    Ok(())
}
fn open_workbench(u: &ShellWindow) -> Result<(), String> {
    let win = u.window().size().to_logical(u.window().scale_factor());
    click(u, 25., u.get_address_top() + 19.);
    expect(
        u.get_panel() == "workspaces",
        "did not open real workspace picker",
    )?;
    let rows = u.get_menu_items().row_count();
    let panel_height = (66.0 + (rows as f32) * 36. + 41.).min(win.height - 18.);
    let top = (win.height - panel_height - 10.).max(8.);
    click(u, 110., top + 59.);
    for c in "Field Review".chars() {
        key(u, c.to_string().into());
    }
    key(u, Key::Return.into());
    Ok(())
}
struct Flow {
    phase: u8,
    began: Instant,
    phase_began: Instant,
    hold: Instant,
    origin: String,
    scenario: Scenario,
    retried: bool,
    tabs_before: usize,
    old_tab: model::Id,
    resize_sent: bool,
    history_number: usize,
    history_scroll: i32,
    history_retried: bool,
    dense_started: bool,
}
impl Flow {
    fn new(port: u16, scenario: Scenario) -> Self {
        Self {
            phase: 0,
            began: Instant::now(),
            phase_began: Instant::now(),
            hold: Instant::now(),
            origin: format!("https://localhost:{port}"),
            scenario,
            retried: false,
            tabs_before: 0,
            old_tab: 0,
            resize_sent: false,
            history_number: 0,
            history_scroll: 0,
            history_retried: false,
            dense_started: false,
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
        // The entire native X11 run also includes software snapshots and
        // dozens of distinct user actions. Bound a stuck phase independently.
        if self.began.elapsed() > Duration::from_secs(55)
            || self.phase_began.elapsed() > Duration::from_secs(14)
        {
            let b = app.borrow();
            return Err(format!(
                "HTTPS UI phase {} timed out (phase {:?}, total {:?}): size {:?}, scale {}, visible {}, pending {}, notice {:?}.",
                self.phase, self.phase_began.elapsed(), self.began.elapsed(),
                u.window().size(), u.window().scale_factor(), u.window().is_visible(),
                b.https_pending(), b.notice
            ));
        }
        let first = format!("{}{}", self.origin, FIRST);
        let second = format!("{}{}", self.origin, SECOND);
        if self.phase > 0
            && !matches!(self.phase, 16 | 20 | 22 | 32 | 34)
            && app.borrow().https_pending()
        {
            return Ok(false);
        }
        if self.scenario == Scenario::Disabled {
            if self.phase == 0 {
                expect(
                    !app.borrow().https_enabled() && !u.get_https_lab_enabled(),
                    "An ordinary launch of the optional binary already enabled test networking",
                )?;
                enter(u, &format!("{}/start", self.origin))?;
                self.phase = 1;
                self.phase_began = Instant::now();
                return Ok(false);
            }
            let app = app.borrow();
            expect(
                !app.https_enabled()
                    && !app.https_pending()
                    && !u.get_connection_info_visible()
                    && app.browser.active().place().web_address().is_none(),
                "The ordinary browser gave local network authority to a typed HTTPS address",
            )?;
            fs::write(out.join("disabled-network.json"),br#"{"entered_real_address":true,"lab_not_enabled":true,"web_document_mounted":false}"#)
                .map_err(|e|e.to_string())?;
            println!("PASS the ordinary launch of the lab-capable binary does not grant network access to a typed HTTPS address.");
            return Ok(true);
        }
        if let Scenario::Dns(_) = self.scenario {
            let at = |name| {
                let port = self.origin.rsplit(':').next().unwrap();
                format!("https://{name}.katakage.example:{port}/")
            };
            let current = match self.phase {
                2 | 3 => Some((at("missing"), "ADDRESS NOT FOUND", true)),
                5 => Some((at("no-address"), "NO ADDRESS IN DNS", true)),
                6 => Some((at("failed"), "DNS UNAVAILABLE", true)),
                7 => Some((at("found"), "DNS CHECK ONLY", false)),
                _ => None,
            };
            if let Some((address, state, retry)) = &current {
                error_visible(u, address, state, *retry)?;
                let b = app.borrow();
                expect(
                    !u.get_error_untrusted()
                        && b.view
                            .as_ref()
                            .is_some_and(|view| view.page.title == "Katakage Reading Lab")
                        && b.browser.active().address() == first
                        && b.https_error_address() == Some(address.as_str()),
                    "DNS did not preserve the previous article and exact typed error address",
                )?;
            }
            match self.phase {
                0 => enter(u, &first)?,
                1 => {
                    page(u, app, &first, HEADING)?;
                    enter(u, &at("missing"))?;
                }
                2 => {
                    error_details(u);
                    expect(
                        u.get_error_expanded() && u.get_error_details().contains("does not exist"),
                        "the DNS failure lacked its specific Details",
                    )?;
                    frame("dns-name-missing.png")?;
                    click(u, u.get_error_retry_x(), u.get_error_action_y());
                }
                3 => error_back(u),
                4 => {
                    page(u, app, &first, HEADING)?;
                    enter(u, &at("no-address"))?;
                }
                5 => enter(u, &at("failed"))?,
                6 => enter(u, &at("found"))?,
                7 => error_back(u),
                8 => {
                    page(u, app, &first, HEADING)?;
                    expect(!u.get_error_visible(), "Back did not dismiss DNS status")?;
                    fs::write(
                        out.join("dns-ui-receipt.json"),
                        serde_json::json!({
                            "typed_real_address": true,
                            "details_and_retry_used": true,
                            "back_restored_previous_article": true,
                            "nxdomain_distinct_from_nodata_servfail_and_positive_dns": true,
                            "no_dns_answer_authorized_loading": true
                        })
                        .to_string(),
                    )
                    .map_err(|e| e.to_string())?;
                    println!("PASS real address field displays separate DNS outcomes; Details, Retry and Back work.");
                    return Ok(true);
                }
                _ => return Err("Invalid DNS test phase.".into()),
            };
            self.phase += 1;
            self.phase_began = Instant::now();
            return Ok(false);
        }
        #[cfg(target_os = "linux")]
        if self.scenario == Scenario::Isolated {
            let expected = |addr: &str, phrase: &str| {
                let b = app.borrow();
                let loaded = b.view.as_ref().and_then(|v| v.projected_text());
                expect(
                    b.browser.active().address() == addr && u.get_address().as_str() == addr
                        && loaded.is_some_and(|text| text.contains(phrase))
                        && b.view.as_ref().is_some_and(|v| v.local_root().is_none())
                        && b.isolated_projection_abi().is_some_and(|abi| abi >= 6)
                        && b.scene.as_ref().is_some_and(|s| s.ops().len() == 1)
                        && !u.get_error_visible(),
                    &format!("The actual address field did not mount only a validated isolated projection for {addr}"),
                )
            };
            match self.phase {
                0 => enter(u, &format!("{}/start", self.origin))?,
                1 => {
                    expected(&first, HEADING)?;
                    let hit = {
                        let b = app.borrow();
                        let sc = b.scene.as_ref().ok_or("missing isolated scene")?;
                        let link = sc
                            .keyboard_links()
                            .iter()
                            .find(|l| {
                                l.accessible_name.as_deref() == Some("Read the second article")
                            })
                            .ok_or("missing isolated link")?;
                        expect(
                            link.href == second,
                            "isolated link did not resolve to the exact approved second article",
                        )?;
                        expect(
                            sc.keyboard_links()
                                .iter()
                                .all(|l| l.href.starts_with(self.origin.as_str())),
                            "isolated projection published a link outside the fixture",
                        )?;
                        let r = link
                            .rects
                            .first()
                            .ok_or("isolated link lacks hit geometry")?;
                        (
                            u.get_page_origin_x() + (r.x + r.w / 2) as f32,
                            u.get_page_origin_y()
                                + (r.y + r.h / 2 - b.browser.active().scroll) as f32,
                        )
                    };
                    frame("01-isolated-reading.png")?;
                    let p = image::open(out.join("01-isolated-reading.png"))
                        .map_err(|e| e.to_string())?
                        .to_rgb8();
                    let mint = p.pixels().filter(|v| v.0 == [51, 173, 116]).count();
                    expect(
                        mint >= 100,
                        "the real UI frame did not display the isolated PNG's actual mint pixels",
                    )?;
                    click(u, hit.0, hit.1);
                }
                2 => {
                    expected(&second, "Inland contour lines")?;
                    frame("02-isolated-linked-article.png")?;
                    native_back(u, false);
                }
                3 => {
                    expected(&first, HEADING)?;
                    expect(
                        u.get_forward_enabled(),
                        "Back in the isolated path did not preserve Forward",
                    )?;
                    native_back(u, true);
                }
                4 => {
                    expected(&second, "Inland contour lines")?;
                    enter(u, &format!("{}/history/0", self.origin))?;
                }
                5 => {
                    expected(&format!("{}/history/0", self.origin), "Archive page 0")?;
                    frame("03-isolated-scroll-top.png")?;
                    key(u, Key::End.into());
                    key(u, Key::Home.into());
                    expect(!app.borrow().refreshing_isolated_projection(), "returning to the already displayed viewport did not cancel its stale repaint")?;
                    key(u, Key::End.into());
                }
                6 => {
                    let b = app.borrow();
                    let p = b
                        .view
                        .as_ref()
                        .and_then(|v| v.projected())
                        .ok_or("lost the isolated scrolling view")?;
                    expect(
                        p.offset() > 200 && p.offset() == b.browser.active().scroll,
                        "the isolated child did not repaint where the real End key scrolled",
                    )?;
                    drop(b);
                    frame("04-isolated-scroll-bottom.png")?;
                    let first_frame = fs::read(out.join("03-isolated-scroll-top.png"))
                        .map_err(|e| e.to_string())?;
                    let last_frame = fs::read(out.join("04-isolated-scroll-bottom.png"))
                        .map_err(|e| e.to_string())?;
                    expect(
                        first_frame != last_frame,
                        "scrolling presented the previous viewport",
                    )?;
                    key(u, Key::Home.into());
                }
                7 => {
                    let hit = {
                        let b = app.borrow();
                        let sc = b.scene.as_ref().ok_or("missing archive projection")?;
                        let published = sc
                            .keyboard_links()
                            .iter()
                            .find(|l| l.accessible_name.as_deref() == Some("К описанию"))
                            .ok_or("the Cyrillic section link is not visible at the top")?;
                        let r = published.rects[0];
                        (
                            u.get_page_origin_x() + (r.x + r.w / 2) as f32,
                            u.get_page_origin_y()
                                + (r.y + r.h / 2 - b.browser.active().scroll) as f32,
                        )
                    };
                    click(u, hit.0, hit.1);
                }
                8 => {
                    let fragment = url::Url::parse(&format!("{}/history/0#описание", self.origin))
                        .map_err(|e| e.to_string())?;
                    expected(fragment.as_str(), "Описание архива")?;
                    let b = app.borrow();
                    expect(
                        b.browser.active().scroll > 200
                            && b.scene.as_ref().is_some_and(|s| {
                                s.outline().iter().any(|h| h.name == "Описание архива")
                            }),
                        "the isolated viewport did not reveal the Cyrillic anchor",
                    )?;
                    drop(b);
                    frame("04b-isolated-cyrillic-anchor.png")?;
                    native_back(u, false);
                }
                9 => {
                    expected(&format!("{}/history/0", self.origin), "Archive page 0")?;
                    expect(
                        app.borrow().browser.active().scroll == 0,
                        "Back after an isolated anchor did not restore the prior top position",
                    )?;
                    u.window().set_size(LogicalSize::new(1140., 620.));
                    enter(u, &format!("{}/responsive", self.origin))?;
                }
                10 => {
                    expected(
                        &format!("{}/responsive", self.origin),
                        "Responsive research notes",
                    )?;
                    let p = app.borrow();
                    expect(
                        p.view
                            .as_ref()
                            .and_then(|v| v.projected())
                            .is_some_and(|p| p.view_width() > 680),
                        "the wide isolated viewport did not use its actual CSS width",
                    )?;
                    drop(p);
                    frame("05-isolated-wide.png")?;
                    u.window().set_size(LogicalSize::new(684., 580.));
                }
                11 => {
                    let b = app.borrow();
                    let p = b
                        .view
                        .as_ref()
                        .and_then(|v| v.projected())
                        .ok_or("lost isolated responsive projection")?;
                    // Native resize can be delivered in the next event-loop turn.
                    if p.view_width() > 680 || b.refreshing_isolated_projection() {
                        return Ok(false);
                    }
                    drop(b);
                    expected(
                        &format!("{}/responsive", self.origin),
                        "Responsive research notes",
                    )?;
                    frame("06-isolated-narrow.png")?;
                    for (file, color) in [
                        ("05-isolated-wide.png", [0x23, 0x42, 0x52]),
                        ("06-isolated-narrow.png", [0x4f, 0x36, 0x46]),
                    ] {
                        let p = image::open(out.join(file))
                            .map_err(|e| e.to_string())?
                            .to_rgb8();
                        expect(p.pixels().filter(|v| v.0 == color).count() >= 500,
                               "the isolated renderer did not repaint the CSS media query for the real new width")?;
                    }
                    enter(u, &format!("{}/isolation-assets", self.origin))?;
                }
                12 => {
                    expected(
                        &format!("{}/isolation-assets", self.origin),
                        "Restricted assets do not enter this page",
                    )?;
                    let b = app.borrow();
                    expect(b.scene.as_ref().is_some_and(|s| s.keyboard_links().is_empty()),
                           "a forbidden filesystem or foreign action appeared in the isolated projection")?;
                    drop(b);
                    enter(u, &format!("{}/cross", self.origin))?;
                }
                13 => {
                    expected(
                        &format!("{}/isolation-assets", self.origin),
                        "Restricted assets do not enter this page",
                    )?;
                    expect(
                        u.get_notice().contains("approved HTTPS test origin"),
                        "cross-origin redirect was not blocked by the browser",
                    )?;
                    enter(u, &format!("{}/downgrade", self.origin))?;
                }
                14 => {
                    expected(
                        &format!("{}/isolation-assets", self.origin),
                        "Restricted assets do not enter this page",
                    )?;
                    expect(
                        u.get_notice().contains("approved HTTPS test origin"),
                        "HTTPS redirect to HTTP was not blocked by the browser",
                    )?;
                    let proof = serde_json::json!({
                        "typed_real_address": true, "isolated_projection_only": true,
                        "png_observed_in_actual_window": true, "same_origin_link_clicked": true,
                        "back_and_forward_used": true, "no_local_authority": true,
                        "keyboard_scrolled_and_changed_actual_pixels": true,
                        "cyrillic_anchor_and_back_reuse_same_loaded_article": true,
                        "native_resize_reapplied_css_media_query": true,
                        "unsafe_asset_and_document_redirects_denied": true,
                        "isolated_renderer_landlock_abi": app.borrow().isolated_projection_abi(),
                    });
                    fs::write(out.join("isolated-ui-receipt.json"), proof.to_string())
                        .map_err(|e| e.to_string())?;
                    println!("PASS native isolated address, controlled HTTPS link, Back/Forward, responsive rendering and redirect boundaries.");
                    return Ok(true);
                }
                _ => return Err("Invalid isolated browser phase.".into()),
            };
            self.phase += 1;
            self.phase_began = Instant::now();
            return Ok(false);
        }
        if self.scenario == Scenario::Large {
            if self.phase == 0 {
                enter(u, &format!("{}/start", self.origin))?;
                self.phase = 1;
                self.phase_began = Instant::now();
                return Ok(false);
            }
            page(u, app, &first, HEADING)?;
            let app = app.borrow();
            let rendered = u.get_page_image().size();
            let area = u64::from(rendered.width) * u64::from(rendered.height);
            expect(
                app.https_bitmap_count() == 1
                    && app.last_row_update == Some(katakage::paint::ScrollPaint::Unchanged)
                    && app.clean_frame.is_none()
                    && (2_500_001..6_000_000).contains(&area),
                "Large viewport fell back to the UI renderer, retained a duplicate, or did not publish the expected dimensions",
            )?;
            let proof = serde_json::json!({
                "width": rendered.width,
                "height": rendered.height,
                "physical_pixels": area,
                "worker_frames": app.https_bitmap_count(),
                "last_paint_reused_exact_background_frame": true,
                "large_duplicate_rgb_buffer_not_retained": true,
                "entry": "ordinary address field (typing and Return)",
                "surface": "exact Slint component, offscreen",
            });
            fs::write(out.join("large-frame.json"), proof.to_string())
                .map_err(|e| e.to_string())?;
            drop(app);
            frame("large-prepared.png")?;
            pixels(&out.join("large-prepared.png"))?;
            println!("PASS more than 2.5 million physical pixels were prepared by the broker after the ordinary HTTPS address entry.");
            return Ok(true);
        }
        if self.scenario == Scenario::Http {
            let at = format!("{}/service-reading", self.origin);
            let login = format!("{}/identity-wall", self.origin);
            match self.phase {
                0 => enter(u, &at)?,
                1 => {
                    error_visible(u, &at, "HTTPS CONNECTION VERIFIED", true)?;
                    expect(u.get_error_title() == "The server is temporarily unavailable"
                        && !u.get_error_untrusted() && app.borrow().view.is_none(),
                        "A real 503 did not explain service availability without a certificate warning")?;
                    error_details(u);
                    expect(
                        u.get_error_expanded() && u.get_error_details().contains("HTTP 503"),
                        "The actual server status was missing from browser-owned Details",
                    )?;
                    frame("01-verified-server-unavailable.png")?;
                    click(u, u.get_error_retry_x(), u.get_error_action_y());
                }
                2 => {
                    page(u, app, &at, "Service reading recovered")?;
                    enter(u, &login)?;
                }
                3 => {
                    error_visible(u, &login, "HTTPS CONNECTION VERIFIED", false)?;
                    expect(
                        u.get_error_title() == "This page requires a sign-in"
                            && app.borrow().browser.active().address() == at
                            && !u.get_error_untrusted()
                            && u.get_error_details().contains("HTTP 401"),
                        "A real 401 did not explain that credentials were never requested or sent",
                    )?;
                    key(u, Key::F5.into());
                    expect(
                        !app.borrow().https_pending(),
                        "F5 tried to repeat the no-login response",
                    )?;
                    frame("02-no-credential-prompt.png")?;
                    error_back(u);
                    page(u, app, &at, "Service reading recovered")?;
                    println!("PASS owned HTTP 503 Details and Retry, accurate 401 without a credential prompt, and Back to the verified page.");
                    expect(
                        app.borrow().observe_owned_fixture_transport(true) == Some(1),
                        "The fixture could not reap its initial transport-only child",
                    )?;
                    enter(u, &at)?;
                }
                4 | 6 => {
                    error_visible(u, &at, "TEST NETWORK SERVICE UNAVAILABLE", true)?;
                    expect(
                        app.borrow().browser.active().address() == at
                            && u.get_error_title() == "The test network service stopped"
                            && !u.get_error_untrusted(),
                        "A stopped service was not explained without blaming the server or TLS",
                    )?;
                    if self.phase == 4 {
                        frame("03-restart-owned-test-network-service.png")?;
                    }
                    click(u, u.get_error_retry_x(), u.get_error_action_y());
                    expect(
                        app.borrow().https_pending(),
                        "Only the real Retry button should start recovery",
                    )?;
                }
                5 | 7 => {
                    page(u, app, &at, "Service reading recovered")?;
                    let expected = if self.phase == 5 { 2 } else { 3 };
                    expect(
                        app.borrow().observe_owned_fixture_transport(false) == Some(expected),
                        "Recovery did not start a fresh witnessed transport generation",
                    )?;
                    expect(
                        app.borrow().observe_owned_fixture_transport(true) == Some(expected),
                        "The fixture could not reap its relaunched transport-only child",
                    )?;
                    enter(u, &at)?;
                }
                _ => {
                    error_visible(u, &at, "TEST NETWORK SERVICE UNAVAILABLE", false)?;
                    expect(
                        u.get_error_title() == "The test network service did not recover",
                        "Recovery stopped without explaining the bounded limit",
                    )?;
                    key(u, Key::F5.into());
                    expect(
                        !app.borrow().https_pending(),
                        "Exhausted fixture tried to restart another child",
                    )?;
                    error_back(u);
                    page(u, app, &at, "Service reading recovered")?;
                    expect(
                        app.borrow().observe_owned_fixture_transport(false) == Some(3),
                        "A terminal fixture action unexpectedly changed the transport generation",
                    )?;
                    println!("PASS only explicit Retry recovered the owned transport twice; exhausted recovery gave no retry or network traffic.");
                    return Ok(true);
                }
            }
            self.phase += 1;
            self.phase_began = Instant::now();
            return Ok(false);
        }
        if self.scenario != Scenario::Article && self.phase == 1 {
            let cert = self.scenario == Scenario::Certificate;
            #[cfg(target_os = "linux")]
            let cert = cert || self.scenario == Scenario::IsolatedCertificate;
            let state = if cert {
                "CONNECTION NOT TRUSTED"
            } else {
                "PAGE NOT LOADED"
            };
            error_visible(u, &format!("{}/start", self.origin), state, !cert)?;
            if self.scenario == Scenario::Timeout {
                expect(
                    u.get_error_title() == "The connection timed out",
                    "a timed-out HTTPS response was misclassified",
                )?;
            }
            let details = u.get_error_details();
            expect(
                app.borrow().browser.active().place() == &model::Place::New
                    && app.borrow().view.is_none()
                    && u.get_error_untrusted() == cert,
                "Connection error mounted a document or reported the wrong trust state",
            )?;
            if !self.retried {
                frame(if cert {
                    "01-certificate-rejected.png"
                } else {
                    "01-network-unavailable.png"
                })?;
                // Back is focused on first appearance. Tab to Details; the
                // network case has a Retry button in between. Space operates it.
                key(u, Key::Tab.into());
                if !cert {
                    key(u, Key::Tab.into());
                }
                key(u, " ".into());
                expect(
                    u.get_error_expanded(),
                    "keyboard Details action did not expand",
                )?;
                frame("02-details.png")?;
                error_details(u);
                expect(!u.get_error_expanded(), "pointer could not close Details")?;
                if !cert {
                    click(u, u.get_error_retry_x(), u.get_error_action_y());
                    expect(
                        app.borrow().https_pending(),
                        "network Retry did not begin request",
                    )?;
                    self.retried = true;
                    return Ok(false);
                }
                key(u, Key::F5.into());
                expect(
                    !app.borrow().https_pending(),
                    "Reload should not offer retry or bypass an untrusted connection",
                )?;
            }
            error_back(u);
            expect(
                !u.get_error_visible()
                    && u.get_address().is_empty()
                    && app.borrow().browser.active().place() == &model::Place::New,
                "Back did not restore the original empty tab",
            )?;
            fs::write(
                out.join("browser-error.json"),
                serde_json::json!({
                    "entry": "real address field",
                    "state": state,
                    "keyboard_details": true,
                    "details": details.as_str(),
                    "back_restored_original": true,
                    "retry_permitted": !cert,
                    "document_mounted": false,
                })
                .to_string(),
            )
            .map_err(|e| e.to_string())?;
            println!("PASS {state}: accurate address, browser-owned Details and Back; no document mounted.");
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
                expect(u.get_connection_info_visible() && u.get_https_verified_address().as_str() == first,
                    "The live article did not display connection information for its exact verified address")?;
                click(u, u.get_connection_info_x(), u.get_connection_info_y());
                expect(u.get_panel() == "https-info" && u.get_panel_title() == "Verified HTTPS connection"
                    && u.get_panel_note().contains("certificate was verified")
                    && u.get_panel_note().contains("does not verify the site's content")
                    && !app.borrow().https_pending(),
                    "The real connection affordance did not open a truthful browser-owned explanation")?;
                frame("01a-verified-connection-details.png")?;
                key(u, Key::Escape.into());
                expect(
                    u.get_panel().is_empty(),
                    "Escape did not close the connection details popover",
                )?;
                page(u, app, &first, HEADING)?;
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
                middle_label(u, app, "Open local browser document")?;
                expect(
                    app.borrow().browser.tabs.len() == self.tabs_before
                        && !app.borrow().https_pending()
                        && note().contains("approved HTTPS"),
                    "Opening a background tab did not preserve the website/local-document boundary",
                )?;
                click_label(u, app, "Open an unavailable title")?;
            }
            6 => {
                let missing = format!("{}/articles/notes.html", self.origin);
                error_visible(u, &missing, "HTTPS CONNECTION VERIFIED", true)?;
                expect(
                    u.get_error_details().contains("HTTP 404"),
                    "Incorrect HTTP error details",
                )?;
                expect(
                    app.borrow().browser.active().address() == first,
                    "A failed response entered history",
                )?;
                if !self.retried {
                    frame("03-article-missing-link.png")?;
                    error_details(u);
                    expect(u.get_error_expanded(), "404 Details did not expand")?;
                    frame("04-article-details.png")?;
                    click(u, u.get_error_retry_x(), u.get_error_action_y());
                    expect(
                        app.borrow().https_pending(),
                        "404 Retry did not begin an approved HTTPS request",
                    )?;
                    self.retried = true;
                    return Ok(false);
                }
                error_back(u);
                kept()?;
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
                enter(u, &format!("{}/missing-redirect", self.origin))?;
                expect(
                    app.borrow().https_pending() && u.get_address().as_str() == first,
                    "pending typed URL replaced the address of the last verified document",
                )?;
            }
            12 => {
                error_visible(
                    u,
                    &format!("{}/articles/notes.html", self.origin),
                    "HTTPS CONNECTION VERIFIED",
                    true,
                )?;
                // Toolbar Back dismisses rather than traveling past the last
                // successfully committed location/history entry.
                native_back(u, false);
                kept()?;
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
                expect(
                    app.borrow().https_layout_counts().0 > 0,
                    "No actual in-memory background layout was adopted by the browser",
                )?;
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
            19 => {
                {
                    let b = app.borrow();
                    expect(b.view.as_ref().and_then(|v| v.local_path()).is_some()
                        && b.scene.as_ref().is_some_and(|s| !s.find(LOCAL, 1).is_empty()),
                        "an explicit user-entered local file no longer works independently of the lab's web pages")?;
                }
                enter(u, &format!("{}/responsive", self.origin))?;
            }
            20 => {
                if !self.resize_sent {
                    expect(
                        app.borrow().https_pending(),
                        "Responsive article did not begin while still at the original width",
                    )?;
                    u.window().set_size(LogicalSize::new(720., 620.));
                    self.resize_sent = true;
                    return Ok(false);
                }
                if app.borrow().https_pending() {
                    return Ok(false);
                }
                page(
                    u,
                    app,
                    &format!("{}/responsive", self.origin),
                    "Responsive research notes",
                )?;
                expect(
                    app.borrow().https_layout_counts().1 > 0,
                    "The app did not reject a prepared layout for the previous viewport",
                )?;
                frame("05-resized-layout.png")?;
                let p = image::open(out.join("05-resized-layout.png"))
                    .map_err(|e| e.to_string())?
                    .to_rgb8();
                expect(p.pixels().filter(|v| v.0==[79,54,70]).count() > 2000,
                    "Page retained the old stylesheet viewport rather than rendering the narrow layout")?;
            }
            21 => {
                self.old_tab = app.borrow().browser.active().id;
                enter(u, &format!("{}/larger-article", self.origin))?;
            }
            22 => {
                if !app.borrow().https_is_preparing() {
                    expect(app.borrow().https_pending(), "The owned article completed before real background layout could be observed")?;
                    return Ok(false);
                }
                chord(u, Key::Control, "t");
                expect(
                    u.get_is_new() && app.borrow().browser.active().id != self.old_tab,
                    "Opening another tab blocked behind background article layout",
                )?;
                enter(u, &second)?;
            }
            23 => {
                page(u, app, &second, "Inland contour lines")?;
                expect(
                    app.borrow().browser.active().id != self.old_tab,
                    "Canceled layout was mounted into the replacement tab",
                )?;
                chord(u, Key::Control, "w");
            }
            24 => {
                page(
                    u,
                    app,
                    &format!("{}/responsive", self.origin),
                    "Responsive research notes",
                )?;
                u.window().set_size(LogicalSize::new(900., 620.));
            }
            25 => {
                if u.window()
                    .size()
                    .to_logical(u.window().scale_factor())
                    .width
                    < 730.
                {
                    return Ok(false);
                }
                enter(u, &format!("{}/identity-note", self.origin))?;
            }
            26 => {
                page(
                    u,
                    app,
                    &format!("{}/identity-note", self.origin),
                    "Container reading note",
                )?;
                expect(
                    app.borrow().browser.active().container == 0,
                    "test started outside Default container",
                )?;
                key(u, Key::F5.into());
            }
            27 => {
                page(
                    u,
                    app,
                    &format!("{}/identity-note", self.origin),
                    "Container reading note",
                )?;
                open_editorial_container(u)?;
                expect(
                    app.borrow().browser.active().container == 1
                        && u.get_is_new()
                        && app.borrow().view.is_none(),
                    "the Editorial tab inherited the previous remote page",
                )?;
                enter(u, &format!("{}/identity-note", self.origin))?;
            }
            28 => {
                page(
                    u,
                    app,
                    &format!("{}/identity-note", self.origin),
                    "Container reading note",
                )?;
                expect(
                    app.borrow().browser.active().container == 1,
                    "wrong account context",
                )?;
                key(u, Key::F5.into());
            }
            29 => {
                page(
                    u,
                    app,
                    &format!("{}/identity-note", self.origin),
                    "Container reading note",
                )?;
                chord(u, Key::Control, "w");
            }
            30 => {
                page(
                    u,
                    app,
                    &format!("{}/identity-note", self.origin),
                    "Container reading note",
                )?;
                expect(
                    app.borrow().browser.active().container == 0,
                    "closing the new scope did not restore Default",
                )?;
                open_workbench(u)?;
                expect(app.borrow().browser.workspace().name == "Field Review" &&
                    app.borrow().browser.active().container == 0 && u.get_is_new(),
                    "a fresh workspace should contain an ordinary Default tab, not another identity")?;
                enter(u, &format!("{}/identity-note", self.origin))?;
            }
            31 => {
                page(
                    u,
                    app,
                    &format!("{}/identity-note", self.origin),
                    "Container reading note",
                )?;
                expect(
                    app.borrow().browser.workspace().name == "Field Review"
                        && app.borrow().browser.active().container == 0,
                    "wrong workspace or identity",
                )?;
                enter(u, &format!("{}/draft-hold", self.origin))?;
                self.hold = Instant::now() + Duration::from_millis(185);
            }
            32 => {
                if Instant::now() < self.hold {
                    return Ok(false);
                }
                expect(
                    app.borrow().https_pending() && u.get_https_loading(),
                    "address edit was not performed during an actual load",
                )?;
                address_draft(u, "Next address draft")?;
            }
            33 => {
                let b = app.borrow();
                expect(
                    b.browser.active().address() == format!("{}/draft-hold", self.origin)
                        && b.scene
                            .as_ref()
                            .is_some_and(|s| !s.find("Waiting for field notes", 1).is_empty())
                        && u.get_address() == "Next address draft"
                        && u.get_address_focused()
                        && !u.get_connection_info_visible()
                        && !u.get_https_loading(),
                    "a completing request overwrote new, unsent address text or failed to mount",
                )?;
                drop(b);
                enter(u, &format!("{}/stop-hold", self.origin))?;
                self.hold = Instant::now() + Duration::from_millis(180);
            }
            34 => {
                if Instant::now() < self.hold {
                    return Ok(false);
                }
                expect(
                    app.borrow().https_pending() && u.get_https_loading(),
                    "loading ended before the user could stop it",
                )?;
                // This is the actual Reload button while it displays Stop.
                click(u, 150., u.get_address_top() + 19.);
                expect(
                    !app.borrow().https_pending() && !u.get_https_loading(),
                    "the Stop button did not cancel",
                )?;
                self.hold = Instant::now() + Duration::from_millis(1150);
            }
            35 => {
                if Instant::now() < self.hold {
                    return Ok(false);
                }
                page(
                    u,
                    app,
                    &format!("{}/draft-hold", self.origin),
                    "Waiting for field notes",
                )?;
                expect(
                    app.borrow()
                        .scene
                        .as_ref()
                        .is_some_and(|s| s.find("Late canceled response", 1).is_empty()),
                    "a stopped request replaced a previously committed page",
                )?;
                enter(u, &format!("{}/compressed-reading", self.origin))?;
            }
            36 => {
                page(
                    u,
                    app,
                    &format!("{}/compressed-reading", self.origin),
                    "Compressed reading note",
                )?;
                frame("06-decoded-html-and-style.png")?;
                pixels(&out.join("06-decoded-html-and-style.png"))?;
                enter(u, &format!("{}/compressed-too-large", self.origin))?;
            }
            37 => {
                page(
                    u,
                    app,
                    &format!("{}/compressed-reading", self.origin),
                    "Compressed reading note",
                )?;
                expect(
                    note().contains("page size limit"),
                    "decoded HTML exceeded its budget without a refusal",
                )?;
                enter(u, &format!("{}/complex-line", self.origin))?;
            }
            38 => {
                let route = if self.dense_started {
                    "/layer-heavy"
                } else {
                    "/complex-line"
                };
                error_visible(u, &format!("{}{route}", self.origin), "DISPLAY LIMIT", true)?;
                expect(
                    app.borrow().browser.active().address()
                        == format!("{}/compressed-reading", self.origin)
                        && u.get_error_details().contains("No partial article")
                        && (!self.dense_started
                            || u.get_error_details().contains("visible layers")),
                    "A display limit committed an incomplete article or hid the actual reason",
                )?;
                if self.dense_started {
                    frame("06a-owned-paint-limit.png")?;
                }
                error_back(u);
                page(
                    u,
                    app,
                    &format!("{}/compressed-reading", self.origin),
                    "Compressed reading note",
                )?;
                if !self.dense_started {
                    self.dense_started = true;
                    enter(u, &format!("{}/layer-heavy", self.origin))?;
                    return Ok(false);
                }
                enter(u, &format!("{}/base/entry", self.origin))?;
            }
            39 => {
                let base_entry = format!("{}/base/entry", self.origin);
                page(u, app, &base_entry, "Owned base reading")?;
                {
                    let app = app.borrow();
                    let scene = app
                        .scene
                        .as_ref()
                        .ok_or("Owned table did not have a scene")?;
                    let at = |name| {
                        scene
                            .find(name, 1)
                            .first()
                            .map(|m| m.bounds[0])
                            .ok_or("Owned table lost a readable cell")
                    };
                    let district = at("Highland district")?;
                    let may = at("May average")?;
                    let june = at("June average")?;
                    let next = at("Next district")?;
                    let west = at("Western article example")?;
                    let east = at("Eastern article example")?;
                    expect(east.x - west.x == 20 && east.y > west.y,
                        "Authenticated HTML did not mirror its logical padding in the real renderer")?;
                    expect(district.x < june.x && may.x == june.x && may.y < june.y && next.x < june.x && next.y > june.y,
                        "Verified article drew a rowspan over a neighboring row or beyond its group")?;
                    for (word, rgb) in [("Document", (85, 174, 135)), ("Root", (158, 134, 162))] {
                        expect(scene.ops().iter().any(|op| matches!(op, katakage::layout::Op::Text {text,style,..} if text == word && style.color == katakage::css::Color(rgb.0,rgb.1,rgb.2))),
                            "Imported CSS color or parent declaration priority is missing in the actual page")?;
                    }
                }
                frame("07-approved-document-base.png")?;
                pixels(&out.join("07-approved-document-base.png"))?;
                let asset_frame = image::open(out.join("07-approved-document-base.png"))
                    .map_err(|e| e.to_string())?
                    .to_rgb8();
                expect(
                    asset_frame
                        .pixels()
                        .filter(|v| v.0 == [179, 109, 66])
                        .count()
                        > 350,
                    "The received static WebP picture did not paint its owned pixel color",
                )?;
                click_label(u, app, "Read inline reference")?;
                expect(
                    !app.borrow().https_pending(),
                    "fragment must not use a document base to navigate off its actual document",
                )?;
                page(
                    u,
                    app,
                    &format!("{base_entry}#reference-section"),
                    "Reference details",
                )?;
                click_label(u, app, "Read selected article")?;
            }
            40 => {
                page(u, app, &second, "Inland contour lines")?;
                native_back(u, false);
            }
            41 => {
                page(
                    u,
                    app,
                    &format!("{}/base/entry#reference-section", self.origin),
                    "Reference details",
                )?;
                enter(u, &format!("{}/evicted-tab", self.origin))?;
            }
            42 => {
                page(
                    u,
                    app,
                    &format!("{}/evicted-tab", self.origin),
                    "Old tab's own observation",
                )?;
                self.old_tab = app.borrow().browser.active().id;
                chord(u, Key::Control, "t");
                expect(
                    app.borrow().browser.active().id != self.old_tab,
                    "New Tab did not create an independent browsing entry",
                )?;
                enter(u, &format!("{}/history/0", self.origin))?;
            }
            43 => {
                let i = self.history_number;
                page(
                    u,
                    app,
                    &format!("{}/history/{i}", self.origin),
                    &format!("Archive page {i}"),
                )?;
                if i == 0 {
                    key(u, Key::End.into());
                    self.history_scroll = app.borrow().browser.active().scroll;
                    expect(
                        self.history_scroll > 30,
                        "fixture did not reach a meaningful scroll offset",
                    )?;
                }
                if i < 8 {
                    self.history_number += 1;
                    enter(
                        u,
                        &format!("{}/history/{}", self.origin, self.history_number),
                    )?;
                    return Ok(false);
                }
            }
            44 => {
                for i in (1..=7).rev() {
                    native_back(u, false);
                    page(
                        u,
                        app,
                        &format!("{}/history/{i}", self.origin),
                        &format!("Archive page {i}"),
                    )?;
                    expect(
                        !app.borrow().https_pending(),
                        "warm history unexpectedly requested the server",
                    )?;
                }
                native_back(u, false);
                expect(app.borrow().https_pending()
                    && u.get_address().as_str() == format!("{}/history/1", self.origin),
                    "Back did not fetch the evicted page without changing the last verified address")?;
            }
            45 => {
                page(
                    u,
                    app,
                    &format!("{}/history/0", self.origin),
                    "Archive page 0",
                )?;
                expect(
                    app.borrow().browser.active().scroll == self.history_scroll
                        && u.get_forward_enabled(),
                    "Refetch failed to restore scroll and the original Forward history",
                )?;
                native_back(u, true);
                expect(
                    app.borrow().https_pending(),
                    "Forward must refetch the next evicted history entry",
                )?;
            }
            46 => {
                if !self.history_retried {
                    let missing = format!("{}/history/1", self.origin);
                    error_visible(u, &missing, "HTTPS CONNECTION VERIFIED", true)?;
                    expect(
                        app.borrow().browser.active().address()
                            == format!("{}/history/0", self.origin),
                        "A failed attempt to restore Forward changed the committed history",
                    )?;
                    click(u, u.get_error_retry_x(), u.get_error_action_y());
                    expect(
                        app.borrow().https_pending(),
                        "History Retry did not initiate one fresh authorized request",
                    )?;
                    self.history_retried = true;
                    return Ok(false);
                }
                page(
                    u,
                    app,
                    &format!("{}/history/1", self.origin),
                    "Archive page 1",
                )?;
                expect(
                    u.get_forward_enabled(),
                    "Forward refetch wrongly appended a new history entry",
                )?;
                native_back(u, false);
            }
            47 => {
                page(
                    u,
                    app,
                    &format!("{}/history/0", self.origin),
                    "Archive page 0",
                )?;
                expect(
                    !app.borrow().https_pending(),
                    "a now-cached page needed an extra request",
                )?;
                let tabs = u.get_tabs();
                let (i, tab) = tabs
                    .iter()
                    .enumerate()
                    .find(|(_, x)| x.id == self.old_tab as i32)
                    .ok_or("The old tab is missing from the actual tab rail")?;
                click(
                    u,
                    24.,
                    80. + i as f32 * 40. + if tab.below_divider { 8. } else { 0. },
                );
                let b = app.borrow();
                expect(b.browser.active().id == self.old_tab && b.https_pending()
                    && b.view.is_none() && b.scene.is_none() && b.clean_frame.is_none()
                    && u.get_page_image().size().width == 0 && u.get_page_semantics().row_count() == 0,
                    "Selecting an evicted tab did not clear the other tab's frame and semantic provider")?;
            }
            48 => {
                page(
                    u,
                    app,
                    &format!("{}/evicted-tab", self.origin),
                    "Old tab's own observation",
                )?;
                expect(
                    app.borrow().browser.active().id == self.old_tab,
                    "Restored the wrong tab",
                )?;
                frame("08-restored-evicted-tab.png")?;
                println!("PASS real tab click clears the old frame/accessibility and refetches only its own evicted page; Back/Forward preserve history and scroll.");
                enter(u, &format!("{}/no-store", self.origin))?;
            }
            49 => {
                let url = format!("{}/no-store", self.origin);
                page(u, app, &url, "Private field note")?;
                click_label(u, app, "Look at the reading details")?;
                expect(
                    !app.borrow().https_pending(),
                    "An anchor inside the still-active no-store article requested a new body",
                )?;
                page(u, app, &format!("{url}#details"), "Observed detail")?;
                click_label(u, app, "Next ordinary landmark")?;
            }
            50 => {
                page(
                    u,
                    app,
                    &format!("{}/cached-landmark", self.origin),
                    "Ordinary public landmark",
                )?;
                expect(
                    !app.borrow()
                        .browser
                        .has_web_document(&format!("{}/no-store", self.origin)),
                    "Departed no-store article was still available in browser memory",
                )?;
                native_back(u, false);
                expect(
                    app.borrow().https_pending(),
                    "Back replayed a no-store article without a new response",
                )?;
            }
            51 => {
                page(
                    u,
                    app,
                    &format!("{}/no-store#details", self.origin),
                    "Observed detail",
                )?;
                native_back(u, true);
                expect(
                    !app.borrow().https_pending(),
                    "Forward fetched the ordinary in-memory article again",
                )?;
                page(
                    u,
                    app,
                    &format!("{}/cached-landmark", self.origin),
                    "Ordinary public landmark",
                )?;
                enter(u, &format!("{}/revalidate-style", self.origin))?;
            }
            52 => {
                page(
                    u,
                    app,
                    &format!("{}/revalidate-style", self.origin),
                    "Volatile style on a field note",
                )?;
                click_label(u, app, "Next ordinary landmark")?;
            }
            53 => {
                page(
                    u,
                    app,
                    &format!("{}/cached-landmark", self.origin),
                    "Ordinary public landmark",
                )?;
                expect(
                    !app.borrow()
                        .browser
                        .has_web_document(&format!("{}/revalidate-style", self.origin)),
                    "Article retaining no-cache CSS was still in the reusable store",
                )?;
                native_back(u, false);
                expect(
                    app.borrow().https_pending(),
                    "Back replayed a page with no-cache CSS without a validated response",
                )?;
            }
            54 => {
                page(
                    u,
                    app,
                    &format!("{}/revalidate-style", self.origin),
                    "Volatile style on a field note",
                )?;
                frame("09-revalidated-style.png")?;
                let image = image::open(out.join("09-revalidated-style.png"))
                    .map_err(|e| e.to_string())?
                    .to_rgb8();
                expect(
                    image.pixels().filter(|v| v.0 == [25, 54, 83]).count() > 350,
                    "Refetched no-cache stylesheet was not part of the actual rendered frame",
                )?;
                let final_profile =
                    serde_json::to_string(&profile.read()?.ok_or("missing disposable profile")?)
                        .map_err(|e| e.to_string())?;
                expect(
                    !final_profile.contains("localhost:")
                        && !final_profile.contains("Private field note"),
                    "A transient web place leaked into the normal profile",
                )?;
                println!("PASS a real HTML no-store directive and real no-cache CSS are displayed only in the active document; Back requests a new verified response.");
                enter(u, &format!("{}/cached-atlas", self.origin))?;
            }
            55 => {
                page(
                    u,
                    app,
                    &format!("{}/cached-atlas", self.origin),
                    "Large cached field atlas",
                )?;
                key(u, Key::End.into());
                self.history_scroll = app.borrow().browser.active().scroll;
                expect(
                    self.history_scroll > 30,
                    "Large article did not establish scroll state",
                )?;
                enter(u, &format!("{}/cached-landmark", self.origin))?;
            }
            56 => {
                let current = format!("{}/cached-landmark", self.origin);
                page(u, app, &current, "Ordinary public landmark")?;
                native_back(u, false);
                expect(
                    app.borrow().https_pending() && u.get_https_loading(),
                    "A large retained Back did not queue its expensive document preparation",
                )?;
                page(u, app, &current, "Ordinary public landmark")?;
                click(u, 150., u.get_address_top() + 19.);
                expect(
                    !app.borrow().https_pending(),
                    "Real Stop did not supersede retained Back work",
                )?;
                page(u, app, &current, "Ordinary public landmark")?;
                native_back(u, false);
                expect(
                    app.borrow().https_pending(),
                    "Restarting Back after Stop found no original history step",
                )?;
            }
            57 => {
                page(
                    u,
                    app,
                    &format!("{}/cached-atlas", self.origin),
                    "Large cached field atlas",
                )?;
                expect(
                    app.borrow().browser.active().scroll == self.history_scroll
                        && u.get_forward_enabled(),
                    "Background cached Back lost the exact offset or next history item",
                )?;
                println!("PASS large cached history is prepared off the UI thread, canceled with the ordinary Stop button, and restored without an HTTP re-fetch.");
                self.tabs_before = app.borrow().browser.tabs.len();
                self.old_tab = app.borrow().browser.active().id;
                self.hold = Instant::now() + Duration::from_millis(330);
                middle_label(u, app, "Open the independent field reading")?;
                let b = app.borrow();
                expect(b.browser.tabs.len() == self.tabs_before + 1
                    && b.browser.active().id == self.old_tab && !b.https_pending()
                    && u.get_tabs().iter().any(|tab| tab.title == "Queued HTTPS page"),
                    "A genuine Middle click failed to leave an unopened same-container tab without changing the displayed article")?;
            }
            58 => {
                if Instant::now() < self.hold {
                    return Ok(false);
                }
                page(
                    u,
                    app,
                    &format!("{}/cached-atlas", self.origin),
                    "Large cached field atlas",
                )?;
                let tabs = u.get_tabs();
                let (i, tab) = tabs
                    .iter()
                    .enumerate()
                    .find(|(_, tab)| tab.title == "Queued HTTPS page")
                    .ok_or("The queued reading tab was not in the real rail")?;
                fs::write(
                    out.join("activate-queued"),
                    b"browser control will now select the approved tab",
                )
                .map_err(|e| e.to_string())?;
                click(
                    u,
                    24.,
                    80. + i as f32 * 40. + if tab.below_divider { 8. } else { 0. },
                );
                let b = app.borrow();
                expect(b.browser.active().id == tab.id as u64
                    && b.browser.active().id != self.old_tab
                    && b.https_pending() && b.view.is_none() && u.get_address().is_empty()
                    && u.get_page_image().size().width == 0,
                    "Selecting the queued tab did not start its own verified request from an empty surface")?;
            }
            _ => {
                page(
                    u,
                    app,
                    &format!("{}/queued-reading", self.origin),
                    "Independent field reading",
                )?;
                let b = app.borrow();
                let prior = b
                    .browser
                    .tabs
                    .iter()
                    .find(|t| t.id == self.old_tab)
                    .ok_or("Previously displayed tab is missing")?;
                expect(
                    b.browser.active().container == prior.container
                        && b.browser.active().workspace == prior.workspace
                        && prior.address() == format!("{}/cached-atlas", self.origin),
                    "Middle click changed the origin document or mixed the identity/workspace",
                )?;
                let saved =
                    serde_json::to_string(&profile.read()?.ok_or("missing disposable profile")?)
                        .map_err(|e| e.to_string())?;
                expect(
                    !saved.contains("Queued HTTPS page")
                        && !saved.contains("queued-reading")
                        && !saved.contains("localhost:"),
                    "The queued or resolved address leaked into the normal profile",
                )?;
                println!("PASS Middle click queues only an approved same-origin tab; a real selection starts its first TLS request without changing identity.");
                return Ok(true);
            }
        }
        self.phase += 1;
        self.phase_began = Instant::now();
        Ok(false)
    }
}
fn service_closed(app: &Rc<RefCell<App>>, out: &Path) -> Result<(), String> {
    expect(
        app.borrow_mut().close_https_service(),
        "transport child was not joined and reaped",
    )?;
    fs::write(
        out.join("transport-reaped.json"),
        r#"{"distinct_verified_process":true,"joined_and_reaped":true}"#,
    )
    .map_err(|e| e.to_string())
}

fn configure_scenario(
    app: &Rc<RefCell<App>>,
    port: u16,
    ca: &Path,
    dns_port: Option<u16>,
    scenario: Scenario,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if matches!(scenario, Scenario::Isolated | Scenario::IsolatedCertificate) {
        return crate::lab_session::configure_isolated(app, port, ca);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = scenario;
    crate::lab_session::configure_dns_fixture(app, port, ca, dns_port)
}

pub(crate) fn run(
    port: u16,
    ca: &Path,
    out: &Path,
    native: bool,
    scenario: Scenario,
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
    let dns_port = if let Scenario::Dns(port) = scenario {
        Some(port)
    } else {
        None
    };
    let mut flow = Flow::new(port, scenario);
    if native {
        let (u, a) = crate::open_native(&seed, Some(profile.clone()), false)?;
        configure_scenario(&a, port, ca, dns_port, scenario)?;
        let weak = u.as_weak();
        let owner = a.clone();
        let od = out.to_owned();
        let result = Rc::new(RefCell::new(None::<Result<(), String>>));
        let result2 = result.clone();
        let timer = Timer::default();
        let requested_size = std::cell::Cell::new(false);
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(90),
            move || {
                // The native quit event can be queued behind a final timer
                // dispatch. Do not execute or overwrite the settled receipt again.
                if result2.borrow().is_some() {
                    return;
                }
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
        service_closed(&owner, out)?;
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
        if scenario == Scenario::Large {
            u.window()
                .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.5 });
            u.window().set_size(LogicalSize::new(1700., 1200.));
        } else {
            u.window().set_size(LogicalSize::new(900., 620.));
        }
        u.window()
            .dispatch_event(WindowEvent::WindowActiveChanged(true));
        if scenario != Scenario::Disabled {
            configure_scenario(&a, port, ca, dns_port, scenario)?;
        }
        loop {
            slint::platform::update_timers_and_animations();
            if flow.tick(&u, &a, &profile, out, |f| scene(&off, &u, &a, out, f))? {
                return if scenario == Scenario::Disabled {
                    Ok(())
                } else {
                    service_closed(&a, out)
                };
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}
