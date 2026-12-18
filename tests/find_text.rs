use katakage::{
    dom::Document,
    layout::{layout, Op},
};
use std::path::Path;
#[test]
fn finds_case_folded_substrings_and_phrases_across_measured_line_breaks() {
    let r = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = r.join("index.html");
    let doc =
        Document::parse("<p>Arcade note</p><p style='display:none'>secret</p><p>École café</p>")
            .unwrap();
    let scene = layout(&doc, 74, &r, &page);
    assert!(scene.find("secret", 10).is_empty());
    assert_eq!(scene.find("ÉCOLE", 10).len(), 1);
    let both = scene.find("arcade note", 10);
    assert_eq!(both.len(), 1);
    assert_eq!(both[0].bounds.len(), 2);
    assert_ne!(both[0].bounds[0].y, both[0].bounds[1].y);
    let word = scene
        .ops()
        .iter()
        .find_map(|op| {
            if let Op::Text { text, rect, .. } = op {
                (text == "Arcade").then_some(*rect)
            } else {
                None
            }
        })
        .unwrap();
    let part = scene.find("cade", 1)[0].bounds[0];
    assert!(part.x > word.x && part.w < word.w);
    assert_eq!(part.x + part.w, word.x + word.w);
}

#[test]
fn wrapping_does_not_inject_spaces_inside_inline_text_or_a_long_word() {
    let source = "<p>No<em>Spaces</em> in a longwordlongword.</p><p>Next paragraph.</p>";
    let doc = katakage::dom::Document::parse(source).unwrap();
    let sc = katakage::layout::layout(
        &doc,
        90,
        std::path::Path::new("."),
        std::path::Path::new("index.html"),
    );
    assert_eq!(sc.find("nospaces", 20).len(), 1);
    assert_eq!(sc.find("longwordlongword", 20).len(), 1);
    assert_eq!(sc.find("WORD. next", 20).len(), 1);
    assert!(sc.find("no spaces", 20).is_empty());
}
