use katakage::{dom::Document, layout};
use std::path::Path;
fn book(markup: &str) -> layout::Scene {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    layout::layout_viewport(&Document::parse(markup).unwrap(), 560, 440, &root, &page)
}
#[test]
fn outline_uses_visible_heading_text_real_geometry_and_local_fragment() {
    let sc=book("<h1 id='intro'>No<em>Space</em><span aria-hidden='true'> Ignore this</span> Here</h1>      <h2 style='display:none'>Not on the page</h2>      <div role='heading' aria-level='3' aria-label='Read under glass'>Visual display</div>      <details><summary>Closed</summary><h2>Hidden in the fold</h2></details>      <h2 role='presentation'>Visual only</h2>");
    let o = sc.outline();
    assert_eq!(o.len(), 2);
    assert_eq!(
        (o[0].level, o[0].name.as_str(), o[0].fragment.as_deref()),
        (1, "NoSpace Here", Some("intro"))
    );
    assert_eq!((o[1].level, o[1].name.as_str()), (3, "Read under glass"));
    assert!(o[0].bounds.h > 0 && o[0].bounds.y < o[1].bounds.y);
    assert!(sc.anchor("intro").is_some());
}
#[test]
fn link_names_separate_same_href_and_keep_image_alt_in_the_reading_order() {
    let sc=book("<a href='study.html'>Before <img src='lightwell.ppm' width='24' alt='Arcade thumbnail'> After</a>      <a href='study.html' aria-label='Override name'>Other label</a>      <a href='study.html' aria-hidden='true'>Not spoken</a>      <a href='study.html'><img src='lightwell.ppm' width='24' alt=''></a>");
    assert_eq!(
        sc.ops()
            .iter()
            .filter(|op| matches!(op, layout::Op::Image(..)))
            .count(),
        2,
        "both ordinary-root references must decode actual images"
    );
    let labels: Vec<_> = sc
        .keyboard_links()
        .iter()
        .map(|n| n.accessible_name.as_deref())
        .collect();
    assert_eq!(
        labels,
        vec![
            Some("Before Arcade thumbnail After"),
            Some("Override name"),
            None,
            None
        ]
    );
}
