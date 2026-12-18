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
