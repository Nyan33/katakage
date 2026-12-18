//! Transient, per-displayed-document find state. Queries never enter a profile or the network.
use katakage::{layout::Scene, paint::Surface, TextMatch};

const LIMIT: usize = 256;
#[derive(Default)]
pub(crate) struct FindBar {
    pub opened: bool,
    pub text: String,
    pub hits: Vec<TextMatch>,
    pub current: usize,
}
impl FindBar {
    pub fn edit(&mut self, text: &str, scene: Option<&Scene>) {
        self.text = text.chars().take(256).collect();
        self.current = 0;
        self.layout_changed(scene);
    }
    pub fn layout_changed(&mut self, scene: Option<&Scene>) {
        self.hits = if self.opened && !self.text.trim().is_empty() {
            scene.map(|s| s.find(&self.text, LIMIT)).unwrap_or_default()
        } else {
            vec![]
        };
        self.current = self.current.min(self.hits.len().saturating_sub(1));
    }
    pub fn step(&mut self, back: bool) {
        let n = self.hits.len();
        if n > 0 {
            self.current = (self.current + if back { n - 1 } else { 1 }) % n;
        }
    }
    pub fn caption(&self) -> String {
        if self.text.trim().is_empty() {
            return String::new();
        }
        match self.hits.len() {
            0 => "No matches".to_owned(),
            LIMIT => format!("{} / {} shown", self.current + 1, LIMIT),
            n => format!("{} / {n}", self.current + 1),
        }
    }
    pub fn reveal(&self, scroll: i32, viewport: i32, height: i32) -> i32 {
        let Some(r) = self.hits.get(self.current).and_then(|h| h.bounds.first()) else {
            return scroll;
        };
        // The small search bar overlays the top of the document. Leave its footprint clear.
        let top_margin = 64.min(viewport / 3);
        if r.y < scroll + top_margin || r.y + r.h > scroll + viewport - 14 {
            (r.y - top_margin).clamp(0, (height - viewport).max(0))
        } else {
            scroll
        }
    }
    pub fn decorate(&self, out: &mut Surface, height: i32, scroll: i32) {
        if !self.opened {
            return;
        }
        out.highlight(&self.hits, height, scroll);
        // Distinguish the active hit without making its glyphs harder to read.
        if let Some(hit) = self.hits.get(self.current) {
            let scale = f64::from(out.device_scale());
            let px = |n: i32| (f64::from(n) * scale).round() as i32;
            for r in &hit.bounds {
                for row in px(r.y + r.h - 1 - scroll)..px(r.y + r.h - scroll) {
                    if row < 0 || row >= out.height as i32 {
                        continue;
                    }
                    for x in px(r.x).max(0)..px(r.x + r.w).min(out.width as i32) {
                        let i = 3 * (row as usize * out.width as usize + x as usize);
                        out.bytes[i..i + 3].copy_from_slice(&[153, 43, 82]);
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
    fn search_wraps_and_scrolls_a_real_laid_out_fixture() {
        let fixture = std::env::temp_dir();
        let d = tempfile::tempdir_in(fixture).unwrap();
        let p = d.path().join("notes.html");
        std::fs::write(
            &p,
            "<h1>Stone bench</h1><p style='margin-top:550px'>The stone bench is cold.</p>",
        )
        .unwrap();
        let view = View::open(&p).unwrap();
        let scene = view.layout(480);
        let mut f = FindBar {
            opened: true,
            ..Default::default()
        };
        f.edit("STONE bench", Some(&scene));
        assert_eq!(f.caption(), "1 / 2");
        assert_eq!(f.reveal(0, 200, scene.height), 0);
        f.step(true);
        assert_eq!(f.caption(), "2 / 2");
        assert!(f.reveal(0, 200, scene.height) > 100);
        f.step(false);
        assert_eq!(f.current, 0);
        f.edit("absent", Some(&scene));
        assert_eq!(f.caption(), "No matches");
        assert_eq!(f.reveal(31, 200, scene.height), 31);
        f.edit("  ", Some(&scene));
        assert_eq!(f.caption(), "");
    }
}
