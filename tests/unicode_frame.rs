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

#[test]
fn japanese_pixels_are_neither_blank_nor_a_question_mark_placeholder() {
    use katakage::{dom::Document, layout, paint::Surface};
    let draw = |t: &str| {
        let html = format!("<main style='font-size:30px'>日本語 {t}</main>");
        let d = Document::parse(&html).unwrap();
        let s = layout::layout_viewport(
            &d,
            360,
            120,
            std::path::Path::new("."),
            std::path::Path::new("index.html"),
        );
        let m = s.find(t, 5);
        assert_eq!(m.len(), 1);
        let frame = Surface::render_at_scale(&s, 120, 0, 1.5);
        assert_eq!((frame.width, frame.height), (540, 180));
        assert!(
            frame
                .bytes
                .chunks_exact(3)
                .filter(|c| c.iter().all(|&a| a < 90))
                .count()
                > 250
        );
        frame.bytes
    };
    assert_ne!(draw("片陰"), draw("??"));
    assert_ne!(draw("漢字"), draw("片陰"));
}
