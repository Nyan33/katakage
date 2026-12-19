//! Small projection for a native accessibility tree, not a second page renderer.
//! Only visible, named headings and links, in authored order. Screen-reader and
//! general web-document coverage is not implied by this intentionally narrow bridge.
use katakage::layout::{Rect, Scene};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: usize,
    pub name: String,
    pub detail: String,
    pub rect: Rect,
    pub link: bool,
}
fn crop(rect: Rect, w: i32, h: i32, top: i32) -> Option<Rect> {
    let x = rect.x.max(0);
    let y = rect.y.saturating_sub(top).max(0);
    let r = rect.x.saturating_add(rect.w).min(w);
    let b = rect.y.saturating_add(rect.h).saturating_sub(top).min(h);
    (r > x && b > y).then_some(Rect {
        x,
        y,
        w: r - x,
        h: b - y,
    })
}
fn union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect {
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
    }
}
pub fn visible(scene: &Scene, w: i32, h: i32, top: i32) -> Vec<Entry> {
    let mut list = Vec::new();
    for head in scene.outline() {
        if let Some(rect) = crop(head.bounds, w, h, top) {
            list.push(Entry {
                id: head.id,
                name: head.name.clone(),
                detail: format!("Heading, level {}", head.level),
                rect,
                link: false,
            });
        }
    }
    for link in scene.keyboard_links() {
        let Some(name) = link
            .accessible_name
            .as_ref()
            .filter(|s| !s.trim().is_empty())
        else {
            continue;
        };
        if let Some(rect) = link
            .rects
            .iter()
            .filter_map(|&r| crop(r, w, h, top))
            .reduce(union)
        {
            list.push(Entry {
                id: link.id,
                name: name.clone(),
                detail: "Local document link".into(),
                rect,
                link: true,
            });
        }
    }
    list.sort_unstable_by_key(|x| x.id);
    list.truncate(128);
    list
}
#[test]
fn clipping_never_publishes_offscreen_targets() {
    let r = Rect {
        x: -2,
        y: 48,
        w: 22,
        h: 30,
    };
    assert_eq!(
        crop(r, 40, 20, 50),
        Some(Rect {
            x: 0,
            y: 0,
            w: 20,
            h: 20
        })
    );
    assert!(crop(r, 40, 20, 90).is_none());
}
