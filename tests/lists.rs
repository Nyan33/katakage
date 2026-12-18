use katakage::{
    dom::Document,
    layout::{layout, Op},
};
use std::path::Path;
#[test]
fn numbering_and_nested_markers_take_real_indents() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    let html="<ol reversed start='4'><li>First<li value='2'>Next<ul><li>Nested</ul><li>Last</ol><ul style='list-style-type:none'><li>Plain</ul>";
    let scene = layout(&Document::parse(html).unwrap(), 380, &root, &page);
    let text = scene
        .ops()
        .iter()
        .filter_map(|op| {
            if let Op::Text { text, rect, .. } = op {
                Some((text.as_str(), rect.x))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    let x = |s| text.iter().find(|(t, _)| *t == s).unwrap().1;
    for mark in ["4.", "2.", "1.", "•"] {
        assert!(text.iter().any(|(t, _)| *t == mark), "{mark}");
    }
    assert!(x("4.") < x("First"));
    assert!(x("•") < x("Nested"));
    assert!(x("Nested") > x("First"));
    assert_eq!(x("Plain"), 0);
}
