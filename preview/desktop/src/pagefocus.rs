//! Keyboard focus refers to an actual anchor, not its href or a single word rectangle.
use katakage::{layout::Scene, paint::Surface};
#[derive(Default)]
pub struct PageFocus {
    pub id: Option<usize>,
}
impl PageFocus {
    pub fn step(&mut self, scene: &Scene, backward: bool) -> bool {
        let links = scene.keyboard_actions();
        let pos = self.id.and_then(|id| links.iter().position(|v| v.id == id));
        let next = match (pos, backward) {
            (None, false) => Some(0),
            (None, true) => links.len().checked_sub(1),
            (Some(i), true) => i.checked_sub(1),
            (Some(i), false) => i.checked_add(1),
        };
        self.id = next.and_then(|i| links.get(i)).map(|l| l.id);
        self.id.is_some()
    }
    pub fn target<'a>(&self, s: &'a Scene) -> Option<katakage::layout::FocusAction<'a>> {
        let id = self.id?;
        s.keyboard_actions().into_iter().find(|t| t.id == id)
    }
    pub fn reveal(&self, scene: &Scene, top: i32, height: i32) -> i32 {
        let Some(r) = self.target(scene).and_then(|l| l.rects.first()) else {
            return top;
        };
        if r.y < top + 8 || r.y + r.h > top + height - 10 {
            (r.y - 16).clamp(0, (scene.height - height).max(0))
        } else {
            top
        }
    }
    pub fn ring(&self, scene: &Scene, out: &mut Surface, scroll: i32) {
        let Some(target) = self.target(scene) else {
            return;
        };
        let scale = f64::from(out.device_scale());
        let px = |n: i32| (f64::from(n) * scale).round() as i32;
        let width = out.width as i32;
        let height = out.height as i32;
        let mut bands = vec![Vec::<(i32, i32)>::new(); out.height as usize + 2];
        for r in target.rects {
            let lo = px(r.x - 2).max(0);
            let hi = (px(r.x + r.w + 2) - 1).min(width - 1);
            if lo > hi {
                continue;
            }
            for y in px(r.y - scroll - 1).max(0)..px(r.y + r.h - scroll + 1).min(height) {
                bands[y as usize + 1].push((lo, hi));
            }
        }
        // Form the outline of each connected line shape, not individual boxes over every word.
        for band in &mut bands {
            band.sort_unstable();
            let mut end = 0;
            for k in 0..band.len() {
                let (lo, hi) = band[k];
                if end > 0 && lo <= band[end - 1].1 + px(5) {
                    band[end - 1].1 = band[end - 1].1.max(hi);
                } else {
                    band[end] = (lo, hi);
                    end += 1;
                }
            }
            band.truncate(end);
        }
        let contains = |spans: &[(i32, i32)], x: i32| {
            let i = spans.partition_point(|&(_, hi)| hi < x);
            spans.get(i).is_some_and(|&(lo, _)| lo <= x)
        };
        let mut pixel = |x: i32, y: usize| {
            let i = 3 * (y * width as usize + x as usize);
            let light = u16::from(out.bytes[i]) * 3
                + u16::from(out.bytes[i + 1]) * 6
                + u16::from(out.bytes[i + 2]);
            out.bytes[i..i + 3].copy_from_slice(if light > 1280 {
                &[119, 30, 65]
            } else {
                &[255, 164, 197]
            });
        };
        for y in 1..bands.len() - 1 {
            let row = &bands[y];
            let above = &bands[y - 1];
            let below = &bands[y + 1];
            for &(lo, hi) in row {
                pixel(lo, y - 1);
                if hi > lo {
                    pixel(hi, y - 1);
                }
                if row == above && row == below {
                    continue;
                }
                for x in lo + 1..hi {
                    if !contains(above, x) || !contains(below, x) {
                        pixel(x, y - 1);
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use katakage::view::View;
    #[test]
    fn distinct_anchors_sharing_href_are_independent_and_tab_can_escape() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("links.html");
        std::fs::write(&p,"<a href='one.html'>Some words which split across three lines</a><p><a href='one.html'>Another anchor to the same file</a></p>").unwrap();
        let view = View::open(&p).unwrap();
        let s = view.layout(120);
        let wide = view.layout(660);
        let mut f = PageFocus::default();
        assert!(f.step(&s, false));
        let first = f.id;
        assert!(f.target(&s).unwrap().rects.len() > 1);
        assert!(f.target(&wide).is_some());
        assert!(f.step(&s, false));
        assert_ne!(f.id, first);
        assert!(!f.step(&s, false));
        assert!(f.id.is_none());
        assert!(f.step(&s, true));
        assert!(f.step(&s, true));
        assert_eq!(f.id, first);
        assert!(!f.step(&s, true));
    }
}
