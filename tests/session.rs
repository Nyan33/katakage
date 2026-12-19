use katakage::view::View;
use std::path::Path;
#[test]
fn history_matches_fixture_navigation() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/index.html");
    let mut v = View::open(&path).unwrap();
    let sc = v.layout(320);
    let (r, _) = &sc.links[0];
    let href = sc.hit(r.x + 1, r.y + 1).unwrap();
    v.follow(href).unwrap();
    assert_eq!(v.page.title, "Study / Field Notes");
    assert!(v.back().unwrap());
    assert_eq!(v.page.title, "Lightwell / Field Notes");
    assert!(v.forward().unwrap());
    assert!(v.follow("missing.html").is_err());
    assert_eq!(v.page.title, "Study / Field Notes");
    v.reload().unwrap();
    assert_eq!(v.page.title, "Study / Field Notes");
}

#[test]
fn scoped_views_do_not_share_root_location_or_history() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let nested = root.join("workbench");
    let mut first = View::open_in(&root, Path::new("index.html")).unwrap();
    let mut second = View::open_in(&nested, Path::new("index.html")).unwrap();
    first.follow("workbench/index.html#references").unwrap();
    assert_eq!(
        first.local_location().unwrap().fragment.as_deref(),
        Some("references")
    );
    assert!(first.layout(420).anchor("references").unwrap() > 0);
    assert_eq!(second.local_location().unwrap().fragment, None);
    assert!(!second.back().unwrap());
    assert!(second.follow("../index.html").is_err());
    assert!(second.follow("%2e%2e/index.html").is_err());
    assert_eq!(second.page.title, "Work Bench / Katakage");
    first.back().unwrap();
    assert_eq!(first.page.title, "Lightwell / Field Notes");
    first.forward().unwrap();
    first.follow("#top").unwrap();
    assert_eq!(
        first.local_location().unwrap().fragment.as_deref(),
        Some("top")
    );
    first.back().unwrap();
    assert_eq!(
        first.local_location().unwrap().fragment.as_deref(),
        Some("references")
    );
}
