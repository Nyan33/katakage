use katakage::{
    controls::ChoiceKind,
    layout::{Interaction, Scene},
    paint::Surface,
    view::View,
};
use std::path::Path;
fn input<'a>(s: &'a Scene, name: &str) -> &'a katakage::controls::ChoiceControl {
    s.choices()
        .iter()
        .find(|c| c.label.as_deref() == Some(name))
        .unwrap()
}
#[test]
fn label_clicks_select_choices_but_do_not_create_navigation_or_account_state() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    let page = Path::new("choices.html");
    let mut v = View::open_in(&root, page).unwrap();
    let mut other = View::open_in(&root, page).unwrap();
    let before = v.layout_viewport(500, 400);
    assert_eq!(before.choices().len(), 5);
    let first = input(&before, "Include field notes");
    assert_eq!(first.kind, ChoiceKind::Checkbox);
    assert!(!first.checked);
    let range = before.find("Include field notes", 2)[0].bounds[0];
    assert_eq!(
        before.interactive_at(range.x + 3, range.y + 3),
        Some(Interaction::Choice(first.key))
    );
    let keys = before.keyboard_items();
    assert!(matches!(keys[0].interaction,Interaction::Choice(k) if k==first.key));
    assert_eq!(keys.len(), 5);
    assert!(!keys
        .iter()
        .any(|k| k.interaction == Interaction::Choice(input(&before, "Unavailable").key)));
    assert!(v.toggle_choice(input(&before, "Unavailable").key).is_err());
    assert!(other.toggle_choice(first.key).is_err());
    assert!(!v.back().unwrap());
    assert!(v.toggle_choice(first.key).unwrap());
    assert!(v.toggle_choice(input(&before, "Cream").key).unwrap());
    let after = v.layout_viewport(500, 400);
    assert!(input(&after, "Include field notes").checked);
    assert!(input(&after, "Cream").checked);
    assert!(!input(&after, "Plain").checked);
    assert!(!input(&other.layout_viewport(500, 400), "Cream").checked);
    let mut same_tab_remount = View::open_in(&root, page).unwrap();
    assert!(same_tab_remount.snapshot_choices().is_none());
    let saved = v.snapshot_choices().unwrap();
    assert!(same_tab_remount.restore_choices(&saved));
    let remount = same_tab_remount.layout_viewport(500, 400);
    assert!(input(&remount, "Include field notes").checked);
    assert!(input(&remount, "Cream").checked);
    assert_ne!(input(&remount, "Cream").key, input(&after, "Cream").key);
    assert!(!input(&other.layout_viewport(500, 400), "Cream").checked);
    let mut different = View::open_in(&root, Path::new("index.html")).unwrap();
    assert!(!different.restore_choices(&saved));
    let a = Surface::render_at_scale(&before, 400, 0, 1.5);
    let b = Surface::render_at_scale(&after, 400, 0, 1.5);
    assert_ne!(a.bytes, b.bytes);
    v.reload().unwrap();
    assert!(v.toggle_choice(first.key).is_err());
    let fresh = v.layout_viewport(500, 400);
    assert!(!input(&fresh, "Include field notes").checked);
    assert!(input(&fresh, "Plain").checked);
}

#[test]
fn checkmark_is_a_rounded_scaled_vector_not_a_character_or_radio() {
    use katakage::{
        dom::Document,
        layout::{layout_viewport, Op},
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    let d=Document::parse("<p><input type='checkbox' checked><input type='checkbox' disabled checked><input type='checkbox'><input type='radio' checked></p>").unwrap();
    let scene = layout_viewport(&d, 180, 120, &root, &root.join("choices.html"));
    assert_eq!(scene.choices().len(), 4);
    let marks: Vec<_> = scene
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Checkmark(r, _, a) => Some((*r, *a)),
            _ => None,
        })
        .collect();
    assert_eq!(
        marks,
        vec![
            (scene.choices()[0].rect, 255),
            (scene.choices()[1].rect, 115)
        ]
    );
    assert!(!scene.ops().iter().any(|op| matches!(op, Op::Text { .. })));
    for z in [1.0_f32, 1.25, 1.5, 2.0] {
        let buf = Surface::render_at_scale(&scene, 120, 0, z);
        let r = marks[0].0;
        let x = (r.x as f32 * z).round() as usize;
        let y = (r.y as f32 * z).round() as usize;
        let size = (((r.x + r.w) as f32 * z).round() as usize - x)
            .min(((r.y + r.h) as f32 * z).round() as usize - y);
        let at = |fx: f32, fy: f32| {
            let i = ((y + (size as f32 * fy).floor() as usize) * buf.width
                + x
                + (size as f32 * fx).floor() as usize)
                * 3;
            &buf.bytes[i..i + 3]
        };
        for (u, v) in [(0.225, 0.515), (0.425, 0.705), (0.785, 0.310)] {
            assert!(
                at(u, v)[1] > 155,
                "a rounded stroke endpoint was missing at {z}"
            );
        }
        assert_eq!(at(0.25, 0.27), [137, 44, 84]);
        assert_eq!(at(0.70, 0.73), [137, 44, 84]);
        let mask: Vec<_> = (2..size - 2)
            .flat_map(|j| (2..size - 2).map(move |i| (i, j)))
            .map(|(i, j)| buf.bytes[((y + j) * buf.width + x + i) * 3 + 1])
            .collect();
        assert!(
            mask.iter().any(|&v| (60..200).contains(&v)),
            "missing antialias coverage"
        );
        assert!(mask.iter().any(|&v| v > 235), "insufficient contrast");
    }
}

#[test]
fn radio_arrows_stay_in_the_laid_out_enabled_group_and_current_document() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    let v = View::open_in(&root, Path::new("choices.html")).unwrap();
    let other = View::open_in(&root, Path::new("choices.html")).unwrap();
    let sc = v.layout(400);
    let p = input(&sc, "Plain").key;
    let c = input(&sc, "Cream").key;
    assert_eq!(v.adjacent_radio(&sc, c, false), Some(p));
    assert_eq!(v.adjacent_radio(&sc, p, true), Some(c));
    assert_eq!(
        v.adjacent_radio(&sc, input(&sc, "Unavailable").key, true),
        None
    );
    assert_eq!(
        v.adjacent_radio(&sc, input(&sc, "Include sketches").key, false),
        None
    );
    assert_eq!(other.adjacent_radio(&sc, p, true), None);
    assert_eq!(v.adjacent_radio(&other.layout(400), p, true), None);
}

#[test]
fn checkbox_has_a_single_inline_gap_without_changing_label_or_hit_box() {
    use katakage::{dom::Document, layout::layout_viewport};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    for (html, before) in [
        (
            "<label><input type='checkbox' checked>Selected</label>",
            false,
        ),
        ("<label><input type='checkbox'> Selected</label>", false),
        (
            "<label>Selected<input type='checkbox' disabled checked></label>",
            true,
        ),
    ] {
        let doc = Document::parse(html).unwrap();
        let sc = layout_viewport(&doc, 220, 85, &root, &root.join("choices.html"));
        let c = &sc.choices()[0];
        let r = sc.find("Selected", 1)[0].bounds[0];
        let one = if before {
            c.rect.x - (r.x + r.w)
        } else {
            r.x - (c.rect.x + c.rect.w)
        };
        assert_eq!(one, 6);
        let gutter_x = if before {
            r.x + r.w + 2
        } else {
            c.rect.x + c.rect.w + 2
        };
        assert_eq!(
            sc.interactive_at(gutter_x, c.rect.y + 8),
            Some(Interaction::Choice(c.key))
        );
        assert_eq!((c.rect.w, c.rect.h), (18, 18));
        assert_eq!(c.label.as_deref(), Some("Selected"));
        let no_label = Document::parse("<input type='checkbox'>Unrelated").unwrap();
        let other = layout_viewport(&no_label, 220, 85, &root, &root.join("choices.html"));
        let dest = &other.choices()[0];
        assert_eq!(
            other.interactive_at(dest.rect.x + dest.rect.w + 2, dest.rect.y + 8),
            None
        );
        if !c.disabled {
            assert_eq!(
                sc.interactive_at(r.x + 1, r.y + 4),
                Some(Interaction::Choice(c.key))
            );
        }
    }
}

#[test]
fn tab_visits_just_one_rendered_radio_in_each_form_in_both_directions() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/radio-order.html");
    let mut v = View::open(&path).unwrap();
    let scene = v.layout(480);
    let id = |name: &str| input(&scene, name).node_id();
    let forward = |v: &View, sc: &Scene, reverse: bool| {
        let mut ids = Vec::new();
        while let Some(next) = v.next_tab_stop(sc, ids.last().copied(), reverse) {
            assert!(ids.len() < 12);
            ids.push(next)
        }
        ids
    };
    assert_eq!(
        forward(&v, &scene, false),
        vec![
            id("Beginning"),
            id("A"),
            id("Other form"),
            id("Unnamed"),
            id("End")
        ]
    );
    assert_eq!(
        forward(&v, &scene, true),
        vec![
            id("End"),
            id("Unnamed"),
            id("Other form"),
            id("B"),
            id("Beginning")
        ]
    );
    assert_eq!(
        v.next_tab_stop(&scene, Some(id("A")), false),
        Some(id("Other form"))
    );
    v.toggle_choice(input(&scene, "B").key).unwrap();
    let after = v.layout(480);
    assert_eq!(
        forward(&v, &after, false),
        vec![
            id("Beginning"),
            id("B"),
            id("Other form"),
            id("Unnamed"),
            id("End")
        ]
    );
    assert!(after.keyboard_items().iter().any(|i| i.id == id("A")));
}
