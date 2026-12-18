//! A framebuffer viewer for the engine, not the finished browser chrome.
use katakage::{layout::Scene, paint::Surface, view::View};
use minifb::{CursorStyle, Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use std::path::PathBuf;
fn targets(scene: &Scene) -> Vec<&str> {
    let mut out = vec![];
    for (_, s) in &scene.links {
        if out.last().copied() != Some(s.as_str()) {
            out.push(s.as_str())
        }
    }
    out
}
fn run() -> Result<(), String> {
    let path = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("fixtures/index.html"));
    let mut view = View::open(&path)?;
    let mut window = Window::new(
        "Katakage",
        900,
        620,
        WindowOptions {
            resize: true,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    window.set_target_fps(30);
    let mut size = (0, 0);
    let mut scroll = 0;
    let mut sc = view.layout(900);
    let mut pixels: Vec<u32> = vec![];
    let mut previous_left = false;
    let mut redraw = true;
    let mut navigate = false;
    let mut selected = None::<usize>;
    while window.is_open() && !window.is_key_down(Key::Escape) {
        let raw = window.get_size();
        let size_next = (raw.0.clamp(1, 4096), raw.1.clamp(1, 4096));
        if size_next != size || navigate {
            size = size_next;
            sc = view.layout(size.0 as i32);
            redraw = true;
            if navigate {
                scroll = 0;
                selected = None;
            }
            navigate = false;
            window.set_title(&format!("{} | Katakage", view.page.title));
        }
        let was = scroll;
        if let Some((_, dy)) = window.get_scroll_wheel() {
            scroll -= (dy * 38.) as i32
        }
        if window.is_key_pressed(Key::PageDown, KeyRepeat::Yes) {
            scroll += size.1 as i32 * 4 / 5
        }
        if window.is_key_pressed(Key::PageUp, KeyRepeat::Yes) {
            scroll -= size.1 as i32 * 4 / 5
        }
        scroll = scroll.clamp(0, (sc.height - size.1 as i32).max(0));
        redraw |= scroll != was;
        let hover = window
            .get_mouse_pos(MouseMode::Discard)
            .and_then(|(x, y)| sc.hit(x as i32, y as i32 + scroll));
        window.set_cursor_style(if hover.is_some() {
            CursorStyle::OpenHand
        } else {
            CursorStyle::Arrow
        });
        let alt = window.is_key_down(Key::LeftAlt) || window.is_key_down(Key::RightAlt);
        let left = window.get_mouse_down(MouseButton::Left);
        let links = targets(&sc);
        if !links.is_empty() && window.is_key_pressed(Key::Tab, KeyRepeat::No) {
            selected = Some(selected.map_or(0, |v| (v + 1) % links.len()));
            redraw = true;
            if let Some((r, _)) = sc.links.iter().find(|(_, s)| s == links[selected.unwrap()]) {
                if r.y < scroll || r.y + r.h > scroll + size.1 as i32 {
                    scroll = r.y.max(0).min((sc.height - size.1 as i32).max(0))
                }
            }
        }
        let key_link = if window.is_key_pressed(Key::Enter, KeyRepeat::No) {
            selected.and_then(|i| links.get(i).copied())
        } else {
            None
        };
        let clicked = if left && !previous_left { hover } else { None };
        previous_left = left;
        let action = if let Some(link) = clicked.or(key_link) {
            Some(view.follow(link).map(|_| true))
        } else if window.is_key_pressed(Key::Backspace, KeyRepeat::No)
            || (alt && window.is_key_pressed(Key::Left, KeyRepeat::No))
        {
            Some(view.back())
        } else if alt && window.is_key_pressed(Key::Right, KeyRepeat::No) {
            Some(view.forward())
        } else if window.is_key_pressed(Key::F5, KeyRepeat::No) {
            Some(view.reload().map(|_| true))
        } else {
            None
        };
        if let Some(result) = action {
            match result {
                Ok(changed) => navigate = changed,
                Err(e) => eprintln!("Navigation: {e}"),
            }
        }
        if redraw {
            let surf = Surface::render(&sc, size.1 as i32, scroll);
            pixels.clear();
            pixels.extend(
                surf.bytes
                    .chunks_exact(3)
                    .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]])),
            );
            if let Some(link) = selected.and_then(|i| links.get(i)) {
                for (r, s) in &sc.links {
                    if s == link {
                        let y = r.y + r.h - 1 - scroll;
                        if (0..size.1 as i32).contains(&y) {
                            let row = y as usize * size.0;
                            for x in r.x.max(0)..(r.x + r.w).min(size.0 as i32) {
                                pixels[row + x as usize] = 0x9a3459;
                            }
                        }
                    }
                }
            }
            redraw = false;
        }
        window
            .update_with_buffer(&pixels, size.0, size.1)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
