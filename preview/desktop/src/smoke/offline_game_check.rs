//! Exercise the real compiled address field and an unmodified, passive OS hint.
//! --require-offline fails rather than fabricating a disconnected machine.
use super::*;
use crate::offline_game::{observed, Connectivity};
pub(crate) fn run(out: &Path, require_offline: bool) -> Result<(), String> {
    let initial = observed();
    if require_offline && initial != Connectivity::Offline {
        return Err(format!("System did not verify an offline state ({initial:?}); this run is NOT an offline acceptance result."));
    }
    fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off.clone()))).map_err(|e| e.to_string())?;
    let u = ShellWindow::new().map_err(|e| e.to_string())?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let profile = Profile(dir.path().join("profile"));
    let seed = profile.built_in()?;
    let app = Rc::new(RefCell::new(App::new(&u, &seed, true)?));
    app.borrow_mut().bind_profile(profile, true);
    wire(&u, &app);
    u.show().map_err(|e| e.to_string())?;
    u.window().set_size(LogicalSize::new(960., 640.));
    u.window()
        .dispatch_event(WindowEvent::WindowActiveChanged(true));
    app.borrow_mut().sync_views(true);
    let enter = |s: &str| {
        chord(&u, Key::Control, "l");
        for c in s.chars() {
            key(&u, c.to_string().into());
        }
        key(&u, Key::Return.into());
    };
    let prior = app.borrow().browser.active().address();
    enter("absent-fixture.html");
    expect(
        !u.get_game_visible() && app.borrow().browser.active().address() == prior,
        "A missing local document was misrepresented as a loss of connectivity",
    )?;
    enter("https://example.org/katakage-offline-qa");
    let after = observed();
    if after != initial {
        return Err(
            "System connectivity changed mid-check; cannot certify an ambiguous observation."
                .into(),
        );
    }
    if initial == Connectivity::Offline {
        expect(
            u.get_game_visible()
                && u.get_game_opened_offline()
                && app.borrow().browser.active().address() == model::TIC_TAC_TOE
                && u.get_address() == model::TIC_TAC_TOE,
            "Real OS offline hint + address + Enter did not show the internal game",
        )?;
        scene(&off, &u, &app, out, "01-system-offline-game.png")?;
        chord(&u, Key::Alt, SharedString::from(Key::LeftArrow).as_str());
        expect(
            !u.get_game_visible() && app.borrow().browser.active().address() == prior,
            "Back did not restore the genuine local page",
        )?;
    } else {
        expect(
            !u.get_game_visible() && app.borrow().browser.active().address() == prior,
            "Online or indeterminate connectivity incorrectly opened an offline game",
        )?;
        scene(&off, &u, &app, out, "01-no-false-offline.png")?;
    }
    chord(&u, Key::Control, "t");
    enter(model::TIC_TAC_TOE);
    expect(
        u.get_game_visible()
            && !u.get_game_opened_offline()
            && app.borrow().browser.active().address() == model::TIC_TAC_TOE,
        "Manual built-in address failed independently of connectivity",
    )?;
    scene(&off, &u, &app, out, "02-direct-game.png")?;
    let history =
        serde_json::to_string(&app.borrow().browser.snapshot()).map_err(|e| e.to_string())?;
    expect(
        !history.contains("example.org") && !history.contains("katakage-offline-qa"),
        "Example HTTP target was retained in local history",
    )?;
    println!("PASS operating system observation: {initial:?}; {}. Direct typed game works. No profile from outside this fixture, internet probe or network change.",if initial==Connectivity::Offline{"actual offline address-bar fallback verified"}else{"negative branch verified; actual offline fallback NOT verified by this run"});
    Ok(())
}

/// Feature-policy coverage only, not evidence of physical network state. The
/// public binary has no force-offline flag or environment override.
#[cfg(test)]
#[test]
fn simulated_positive_policy_opens_only_the_internal_page_and_forgets_the_site() {
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off))).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let seed = dir.path().join("notes.html");
    fs::write(&seed, "<title>Local notes</title><p>Keep this page</p>").unwrap();
    let u = ShellWindow::new().unwrap();
    let a = Rc::new(RefCell::new(App::new(&u, &seed, true).unwrap()));
    wire(&u, &a);
    u.show().unwrap();
    u.window().set_size(LogicalSize::new(800.0, 600.0));
    a.borrow_mut().sync_views(true);
    let home = a.borrow().browser.active().address();
    for invalid in ["missing-local.html", "https://localhost/"] {
        a.borrow_mut().apply_typed_address(invalid, || {
            panic!("local inputs must not ask about connectivity")
        });
        assert!(!u.get_game_visible());
        assert_eq!(a.borrow().browser.active().address(), home);
    }
    let external = "https://example.org/private-test-marker";
    a.borrow_mut()
        .apply_typed_address(external, || Connectivity::Offline);
    assert!(u.get_game_visible() && u.get_game_opened_offline());
    assert_eq!(u.get_address(), model::TIC_TAC_TOE);
    a.borrow_mut().play_game(4);
    let id = a.borrow().browser.active().id;
    let board = a.borrow().games[&id].board();
    assert!(board[4].is_some());
    let saved = serde_json::to_string(&a.borrow().browser.snapshot()).unwrap();
    assert!(!saved.contains("private-test-marker") && !saved.contains("example.org"));
    // Retyping the internal URL is manual entry, not a second OS event.
    a.borrow_mut()
        .apply_typed_address(model::TIC_TAC_TOE, || panic!("internal page queried OS"));
    assert!(u.get_game_visible() && !u.get_game_opened_offline());
    assert_eq!(a.borrow().games[&id].board(), board);
    chord(&u, Key::Alt, SharedString::from(Key::LeftArrow).as_str());
    assert!(!u.get_game_visible());
    assert_eq!(a.borrow().browser.active().address(), home);
}

/// Recreate the application model from its actual disposable on-disk profile.
/// A durable address is useful, but a prior board and historical offline
/// indicator must not masquerade as observations in the new session.
#[cfg(test)]
#[test]
fn a_saved_internal_route_reopens_fresh_while_an_explicit_file_still_wins() {
    let off = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Offscreen(off))).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let profile = Profile(dir.path().join("disposable-profile"));
    let seed = profile.built_in().unwrap();
    let u = ShellWindow::new().unwrap();
    {
        let mut a = App::new(&u, &seed, false).unwrap();
        a.bind_profile(profile.clone(), false);
        a.apply_typed_address("https://example.org/never-store-this-marker", || {
            Connectivity::Offline
        });
        a.play_game(4);
        assert!(u.get_game_opened_offline());
        assert_eq!(
            a.games[&a.browser.active().id]
                .board()
                .into_iter()
                .flatten()
                .count(),
            2
        );
        a.save();
    }
    let raw = fs::read_to_string(profile.0.join("shell-v1.json")).unwrap();
    assert!(!raw.contains("never-store-this-marker") && !raw.contains("example.org"));
    {
        let mut reopened = App::new(&u, &seed, false).unwrap();
        reopened.bind_profile(profile.clone(), false);
        reopened.sync_views(true);
        assert!(reopened.game_active() && u.get_game_visible() && !u.get_game_opened_offline());
        assert_eq!(reopened.browser.active().address(), model::TIC_TAC_TOE);
        assert!(reopened.games[&reopened.browser.active().id]
            .board()
            .iter()
            .all(Option::is_none));
        assert_eq!(u.get_game_status(), "Your turn (X)");
    }
    let mut explicit = App::new(&u, &seed, true).unwrap();
    explicit.bind_profile(profile, true);
    explicit.sync_views(true);
    assert!(!explicit.game_active() && !u.get_game_visible() && !u.get_game_opened_offline());
    assert_eq!(
        explicit.browser.active().place().path(),
        seed.file_name().map(Path::new)
    );
}
