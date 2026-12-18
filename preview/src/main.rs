//! A framebuffer viewer for the engine, not the finished browser chrome.
use katakage::{layout::Interaction, paint::Surface, view::View};
use minifb::{CursorStyle, Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};
use std::path::PathBuf;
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
    let mut sc = view.layout_viewport(900, 620);
    let mut pixels: Vec<u32> = vec![];
    let mut surface: Option<Surface> = None;
    let mut previous_left = false;
    let mut redraw = true;
    let mut navigate = false;
    let mut reflow = false;
    let mut selected = None;
    while window.is_open() && !window.is_key_down(Key::Escape) {
        let raw = window.get_size();
        let size_next = (raw.0.clamp(1, 4096), raw.1.clamp(1, 4096));
        if size_next != size || navigate || reflow {
            size = size_next;
            sc = view.layout_viewport(size.0 as i32, size.1 as i32);
            surface = None;
            redraw = true;
            if navigate {
                scroll = 0;
                selected = None;
            }
            navigate = false;
            reflow = false;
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
            .and_then(|(x, y)| sc.interactive_at(x as i32, y as i32 + scroll));
        window.set_cursor_style(if hover.is_some() {
            CursorStyle::OpenHand
        } else {
            CursorStyle::Arrow
        });
        let alt = window.is_key_down(Key::LeftAlt) || window.is_key_down(Key::RightAlt);
        let left = window.get_mouse_down(MouseButton::Left);
        let links = sc.keyboard_items();
        if !links.is_empty() && window.is_key_pressed(Key::Tab, KeyRepeat::No) {
            let reverse = window.is_key_down(Key::LeftShift) || window.is_key_down(Key::RightShift);
            let current = selected.and_then(|id| links.iter().position(|link| link.id == id));
            let next = match (current, reverse) {
                (Some(i), false) => (i + 1) % links.len(),
                (Some(i), true) => (i + links.len() - 1) % links.len(),
                (None, false) => 0,
                (None, true) => links.len() - 1,
            };
            let target = &links[next];
            selected = Some(target.id);
            redraw = true;
            let r = target.rects[0];
            if r.y < scroll || r.y + r.h > scroll + size.1 as i32 {
                scroll = r.y.max(0).min((sc.height - size.1 as i32).max(0))
            }
        }
        let selected_link = selected.and_then(|id| links.iter().find(|link| link.id == id));
        let key_link = if window.is_key_pressed(Key::Enter, KeyRepeat::No) {
            selected_link.map(|link| link.interaction)
        } else {
            None
        };
        let clicked = if left && !previous_left { hover } else { None };
        previous_left = left;
        let input = clicked.or(key_link);
        let action = if let Some(Interaction::Disclosure(d)) = input {
            reflow = view.toggle_disclosure(d).is_ok();
            None
        } else if let Some(Interaction::Choice(key)) = input {
            reflow = view.toggle_choice(key).is_ok();
            None
        } else if let Some(Interaction::Link(link)) = input {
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
            let surf = if let Some(painted) = &mut surface {
                painted.scroll_to(&sc, scroll);
                painted
            } else {
                surface.insert(Surface::render(&sc, size.1 as i32, scroll))
            };
            // Draw keyboard focus in the presentation buffer, never the clean
            // engine surface that could be reused by the next scroll.
            pixels.clear();
            pixels.extend(
                surf.bytes
                    .chunks_exact(3)
                    .map(|p| u32::from_be_bytes([0, p[0], p[1], p[2]])),
            );
            if let Some(link) = selected_link {
                for r in link.rects {
                    let y = r.y + r.h - 1 - scroll;
                    if (0..size.1 as i32).contains(&y) {
                        let row = y as usize * size.0;
                        for x in r.x.max(0)..(r.x + r.w).min(size.0 as i32) {
                            pixels[row + x as usize] = 0x9a3459;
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
