use katakage::{layout::PageAction, view::View};
use std::path::Path;

#[test]
fn disclosure_toggles_a_real_local_page_without_navigation_or_saved_profile_state() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    let mut v = View::open_in(&root, Path::new("disclosure.html")).unwrap();
    let mut other = View::open_in(&root, Path::new("disclosure.html")).unwrap();
    let scene = v.layout(700);
    let list = scene.disclosures();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].label, "First field observation");
    assert!(!list[0].open);
    assert!(list[1].open);
    assert!(scene.find("arcade light", 2).is_empty());
    assert_eq!(scene.find("initially open", 2).len(), 1);
    let r = list[0].rect;
    assert_eq!(
        scene.action_at(r.x + 1, r.y + r.h / 2),
        Some(PageAction::Disclosure(list[0].key))
    );
    let keys = scene.keyboard_actions();
    assert!(matches!(keys[0].action, PageAction::Disclosure(_)));
    assert!(matches!(
        keys.last().unwrap().action,
        PageAction::Link("gallery.html")
    ));
    assert!(other.toggle_disclosure(list[0].key).is_err());
    assert!(v.toggle_disclosure(list[0].key).unwrap());
    assert!(!v.back().unwrap());
    let open = v.layout(390);
    assert_eq!(open.disclosures().len(), 3);
    assert_eq!(open.find("arcade light", 2).len(), 1);
    assert!(open.find("brushed metal", 2).is_empty());
    let nested = open
        .disclosures()
        .iter()
        .find(|d| d.label == "Material notes")
        .unwrap();
    assert!(v.toggle_disclosure(nested.key).unwrap());
    assert_eq!(v.layout(390).find("brushed metal", 2).len(), 1);
    assert!(!v.toggle_disclosure(list[0].key).unwrap());
    assert!(v.layout(390).find("brushed metal", 2).is_empty());
    assert!(v.toggle_disclosure(list[0].key).unwrap());
    assert_eq!(v.layout(390).find("brushed metal", 2).len(), 1);
    assert!(other.layout(390).find("arcade light", 2).is_empty());
    v.reload().unwrap();
    assert!(v.toggle_disclosure(list[0].key).is_err());
    assert!(v.layout(390).find("arcade light", 2).is_empty());
}
#[test]
fn links_take_priority_inside_a_summary_and_css_can_hide_the_control() {
    use katakage::{dom::Document, layout};
    let d=Document::parse("<details style='display:inline'><summary>Summary <a href='page.html'>next</a> <span style='display:none'>hidden</span></summary>HIDDEN BODY</details><details><summary style='display:none'>Invisible</summary>HIDDEN CTRL</details>").unwrap();
    let s = layout::layout(&d, 500, Path::new("."), Path::new("index.html"));
    assert_eq!(s.disclosures().len(), 1);
    assert_eq!(s.disclosures()[0].label, "Summary next");
    assert!(s.find("HIDDEN BODY", 2).is_empty());
    assert!(s.find("HIDDEN CTRL", 2).is_empty());
    let r = s.links[0].0;
    assert_eq!(
        s.action_at(r.x + 1, r.y + 3),
        Some(PageAction::Link("page.html"))
    );
}
