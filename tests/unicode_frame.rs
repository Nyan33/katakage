use katakage::{dom::Document, layout::layout, paint::Surface};
use std::path::Path;
#[test]
fn composed_accents_and_non_ascii_glyphs_reach_the_pixel_frame() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    let frame = |word: &str| {
        let d = Document::parse(&format!("<p style='font-size:38px'>{word}</p>")).unwrap();
        Surface::render(&layout(&d, 280, &root, &page), 95, 0).bytes
    };
    assert_ne!(frame("café"), frame("caf?"));
    assert_eq!(frame("café"), frame("cafe\u{301}"));
    assert_ne!(frame("Свет"), frame("????"));
}
