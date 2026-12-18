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

#[test]
fn disclosure_snapshots_do_not_restore_into_other_roots_or_edited_pages() {
    struct Temp(std::path::PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Temp(
        std::env::temp_dir().join(format!(
            "katakage-disclosure-snapshot-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )),
    );
    let sub = dir.0.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    let page = sub.join("index.html");
    std::fs::write(
        &page,
        "<details><summary>Test summary</summary><p>Saved body</p></details>",
    )
    .unwrap();
    let mut first = View::open_in(&dir.0, &page).unwrap();
    assert!(first.snapshot_disclosures().is_none());
    let key = first.layout_viewport(500, 350).disclosures()[0].key;
    assert!(first.toggle_disclosure(key).unwrap());
    let snap = first.snapshot_disclosures().unwrap();
    let mut remounted = View::open_in(&dir.0, &page).unwrap();
    let mut other_root = View::open_in(&sub, &page).unwrap();
    assert!(remounted.restore_disclosures(&snap));
    assert_ne!(remounted.layout(500).disclosures()[0].key, key);
    assert!(remounted.layout(500).disclosures()[0].open);
    assert!(!other_root.restore_disclosures(&snap));
    assert!(!other_root.layout(500).disclosures()[0].open);
    assert!(!first.toggle_disclosure(key).unwrap());
    assert!(first.snapshot_disclosures().is_none());
    std::fs::write(
        &page,
        "<details><summary>Edited label!</summary><p>Saved body</p></details>",
    )
    .unwrap();
    let mut edited = View::open_in(&dir.0, &page).unwrap();
    assert!(!edited.restore_disclosures(&snap));
    assert!(!edited.layout(500).disclosures()[0].open);
}
