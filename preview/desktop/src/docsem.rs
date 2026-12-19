//! Small projection for a native accessibility tree, not a second page renderer.
//! Only visible, named headings, links and choices, in authored order. Screen-reader and
//! general web-document coverage is not implied by this intentionally narrow bridge.
use katakage::layout::{Rect, Scene};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: usize,
    pub name: String,
    pub detail: String,
    pub rect: Rect,
    pub kind: Kind,
    pub disabled: bool,
    pub checked: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Heading,
    Link,
    Checkbox,
    Radio,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Heading => "heading",
            Kind::Link => "link",
            Kind::Checkbox => "checkbox",
            Kind::Radio => "radio",
        }
    }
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
                kind: Kind::Heading,
                disabled: false,
                checked: false,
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
                kind: Kind::Link,
                disabled: false,
                checked: false,
            });
        }
    }
    for c in scene.choices() {
        let Some(name) = c.label.as_ref().filter(|n| !n.trim().is_empty()) else {
            continue;
        };
        let Some(rect) = crop(c.rect, w, h, top) else {
            continue;
        };
        use katakage::controls::ChoiceKind;
        let (kind, desc) = match c.kind {
            ChoiceKind::Checkbox => (Kind::Checkbox, "Checkbox"),
            ChoiceKind::Radio => (
                Kind::Radio,
                if c.checked {
                    "Radio option, selected"
                } else {
                    "Radio option, not selected"
                },
            ),
        };
        list.push(Entry {
            id: c.node_id(),
            name: name.clone(),
            detail: desc.into(),
            rect,
            kind,
            disabled: c.disabled,
            checked: c.checked,
        });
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
