//! Client-side title controls for the ordinary Winit browser surface only.
//! The individual actions are sent to its real OS window, never to the desktop.
use super::ShellWindow;
use slint::{
    winit_030::{
        winit::{event::WindowEvent as NativeEvent, window::ResizeDirection},
        EventResult, WinitWindowAccessor,
    },
    ComponentHandle,
};
use std::{cell::Cell, rc::Rc, time::Duration};

fn edge(cmd: &str) -> Option<ResizeDirection> {
    use ResizeDirection::*;
    Some(match cmd {
        "resize-n" => North,
        "resize-ne" => NorthEast,
        "resize-e" => East,
        "resize-se" => SouthEast,
        "resize-s" => South,
        "resize-sw" => SouthWest,
        "resize-w" => West,
        "resize-nw" => NorthWest,
        _ => return None,
    })
}
fn synchronize(u: &ShellWindow) {
    if let Some(value) = u.window().with_winit_window(|native| native.is_maximized()) {
        u.set_window_is_maximized(value);
    }
}
/// Our own command buttons have no valid purpose in a native-decorated window
/// or in a separately saved local app. Unknown commands are ignored.
pub(super) fn install(u: &ShellWindow) {
    u.set_custom_window_chrome(!u.get_standalone());
    // Only the explicit disposable fixture logs which caption command it received.
    // The ordinary browser never logs input or window state.
    let trace = std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new("--native-window-controls-driver"));
    let owner = u.as_weak();
    u.on_window_command(move |cmd| {
        let Some(u) = owner.upgrade() else { return };
        if !u.get_custom_window_chrome() || u.get_standalone() {
            return;
        }
        let win = u.window();
        match cmd.as_str() {
            "close" => win.dispatch_event(slint::platform::WindowEvent::CloseRequested),
            "minimize" => win.set_minimized(true),
            "maximize" => {
                let Some(current) = win.with_winit_window(|native| native.is_maximized()) else {
                    return;
                };
                win.set_maximized(!current);
                synchronize(&u);
            }
            s if s == "drag" || edge(s).is_some() => {
                // Must be called directly from a primary-pointer press. A
                // native move/resize loop, not hand-written mouse offsets.
                let supported = win.with_winit_window(|native| {
                    if s == "drag" {
                        native.drag_window().is_ok()
                    } else if native.is_maximized() {
                        true
                    } else {
                        edge(s).is_some_and(|e| native.drag_resize_window(e).is_ok())
                    }
                });
                if trace {
                    eprintln!("Owned native caption command {s}, accepted {supported:?}, maximized {:?}, size {:?}",win.with_winit_window(|w|w.is_maximized()),win.size());
                }
                if supported == Some(true) {
                    // Once the WM owns this press it may consume the button-up
                    // (observed under Openbox). Cancel only Slint's implicit
                    // grab on the originating strip/grip after its current
                    // pointer callback returns. Never synthesize a click or
                    // change the OS pointer. The next press must hit-test anew.
                    let own = u.as_weak();
                    slint::Timer::single_shot(Duration::ZERO, move || {
                        if let Some(ui) = own.upgrade() {
                            ui.window().dispatch_event(slint::platform::WindowEvent::PointerExited);
                        }
                    });
                }
                if supported == Some(false) {
                    // An unusual backend may reject client-managed gestures.
                    // Give control back to the OS rather than stranding the window.
                    u.set_custom_window_chrome(false);
                }
            }
            _ => {}
        }
    });
    let owner = u.as_weak();
    let queued = Rc::new(Cell::new(false));
    u.window().on_winit_window_event(move |_window, event| {
        if matches!(
            event,
            NativeEvent::Resized(_)
                | NativeEvent::ScaleFactorChanged { .. }
                | NativeEvent::Focused(true)
        ) && !queued.replace(true)
        {
            let weak = owner.clone();
            let pending = queued.clone();
            slint::Timer::single_shot(Duration::ZERO, move || {
                pending.set(false);
                if let Some(u) = weak.upgrade() {
                    synchronize(&u);
                }
            });
        }
        EventResult::Propagate
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn eight_edges_are_exhaustive_and_unknown_words_are_not_native_gestures() {
        for n in ["n", "ne", "e", "se", "s", "sw", "w", "nw"] {
            assert!(edge(&format!("resize-{n}")).is_some());
        }
        for n in [
            "close",
            "maximize",
            "minimize",
            "drag",
            "resize",
            "resize-all",
            "resize-N",
            "",
        ] {
            assert!(edge(n).is_none());
        }
    }
}
