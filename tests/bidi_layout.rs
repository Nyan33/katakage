use katakage::{
    dom::Document,
    layout::{layout, Op},
};
use std::path::Path;
#[test]
fn rtl_inline_runs_reorder_and_align_the_logical_start() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    let d = Document::parse(
        "<p dir='rtl' style='margin:0'>سلام עולם</p><p style='margin:0'>at سلام home</p>",
    )
    .unwrap();
    let sc = layout(&d, 250, &root, &page);
    let words: Vec<_> = sc
        .ops()
        .iter()
        .filter_map(|op| {
            if let Op::Text { text, rect, .. } = op {
                Some((text.as_str(), rect))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(words[0].0, "سلام");
    assert_eq!(words[1].0, "עולם");
    assert!(words[0].1.x > words[1].1.x);
    assert_eq!(words[0].1.x + words[0].1.w, 250);
    assert!(words[2].1.x < words[3].1.x && words[3].1.x < words[4].1.x);
}
