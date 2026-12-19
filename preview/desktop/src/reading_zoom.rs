//! Transient page zoom, independent of OS scale and of the browser chrome.
use std::collections::BTreeMap;
pub(super) const LEVELS: [u16; 8] = [75, 90, 100, 110, 125, 150, 175, 200];
const HOME: usize = 2;
#[derive(Default)]
pub(super) struct ReadingZoom {
    tabs: BTreeMap<super::model::Id, usize>,
}
impl ReadingZoom {
    pub fn percent(&self, tab: super::model::Id) -> u16 {
        LEVELS[*self.tabs.get(&tab).unwrap_or(&HOME)]
    }
    pub fn set(&mut self, tab: super::model::Id, dir: i8, live: &[super::model::Tab]) -> bool {
        self.tabs.retain(|id, _| live.iter().any(|t| t.id == *id));
        let old = *self.tabs.get(&tab).unwrap_or(&HOME);
        let next = match dir {
            1 => (old + 1).min(LEVELS.len() - 1),
            -1 => old.saturating_sub(1),
            _ => HOME,
        };
        if next == HOME {
            self.tabs.remove(&tab);
        } else {
            self.tabs.insert(tab, next);
        }
        old != next
    }
}
#[derive(Clone, Copy)]
pub(super) struct Geometry {
    pub css_w: i32,
    pub css_h: i32,
    x: f32,
    y: f32,
}
impl Geometry {
    pub fn new(w: f32, h: f32, z: f32) -> Self {
        let safe = |v: f32| {
            if v.is_finite() {
                v.clamp(1., 4096.)
            } else {
                1.
            }
        };
        let (w, h) = (safe(w), safe(h));
        let css_w = (w / z).round().clamp(1., 4096.) as i32;
        let css_h = (h / z).round().clamp(1., 4096.) as i32;
        Self {
            css_w,
            css_h,
            x: w / css_w as f32,
            y: h / css_h as f32,
        }
    }
    pub fn point(self, x: f32, y: f32) -> (i32, i32) {
        ((x / self.x).floor() as i32, (y / self.y).floor() as i32)
    }
    pub fn rect(self, r: katakage::layout::Rect) -> katakage::layout::Rect {
        let l = (r.x as f32 * self.x).floor() as i32;
        let t = (r.y as f32 * self.y).floor() as i32;
        katakage::layout::Rect {
            x: l,
            y: t,
            w: ((r.x + r.w) as f32 * self.x).ceil() as i32 - l,
            h: ((r.y + r.h) as f32 * self.y).ceil() as i32 - t,
        }
    }
    pub fn delta(self, v: f32) -> f32 {
        v / self.y
    }
}
