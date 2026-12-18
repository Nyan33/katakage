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
