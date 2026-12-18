//! Pointer gesture over an already laid-out local page. No page data reaches the clipboard
//! unless a user explicitly copies while the document owns keyboard focus.
use katakage::{layout::Scene, TextPoint, TextSelection};
#[derive(Default)]
pub struct Selection {
    down: Option<(i32, i32, Option<TextPoint>)>,
    dragged: bool,
    pub contents: Option<TextSelection>,
}
impl Selection {
    pub fn down(&mut self, scene: &Scene, x: i32, y: i32, scroll: i32) {
        self.contents = None;
        self.dragged = false;
        self.down = Some((x, y, scene.text_position(x, y + scroll)));
    }
    pub fn update(&mut self, scene: &Scene, x: i32, y: i32, scroll: i32) -> bool {
        let Some((sx, sy, anchor)) = self.down else {
            return false;
        };
        if !self.dragged
            && (i64::from(x) - i64::from(sx))
                .abs()
                .max((i64::from(y) - i64::from(sy)).abs())
                < 4
        {
            return false;
        }
        self.dragged = true;
        let next = anchor
            .and_then(|a| {
                scene
                    .text_position(x, y + scroll)
                    .and_then(|b| scene.select_text(a, b))
            })
            .filter(|s| !s.text.is_empty());
        if self.contents == next {
            false
        } else {
            self.contents = next;
            true
        }
    }
    /// In particular, dragging back to the original point must not turn a drag into a link click.
    pub fn release(&mut self) -> bool {
        let click = self.down.take().is_some() && !self.dragged;
        self.dragged = false;
        click
    }
    pub fn cancel(&mut self) {
        self.down = None;
        self.dragged = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use katakage::view::View;
    #[test]
    fn click_threshold_cancel_and_one_way_drag_classification() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("one.html");
        std::fs::write(&p, "<p><a href='other.html'>Paper notebook</a></p>").unwrap();
        let v = View::open(&p).unwrap();
        let sc = v.layout(200);
        let hit = &sc.find("Paper", 1)[0].bounds[0];
        let (x, y) = (hit.x, hit.y + hit.h / 2);
        let mut s = Selection::default();
        s.down(&sc, x, y, 0);
        assert!(!s.update(&sc, x + 2, y, 0));
        assert!(s.release());
        assert!(!s.release());
        s.down(&sc, x, y, 0);
        assert!(s.update(&sc, x + hit.w, y, 0));
        s.update(&sc, x, y, 0);
        assert!(s.contents.is_none());
        assert!(!s.release());
        s.down(&sc, x, y, 0);
        s.cancel();
        assert!(!s.release());
    }
}
