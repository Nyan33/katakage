use katakage::{
    dom::Document,
    font,
    layout::{self, Op},
};
use std::path::Path;

#[test]
fn copying_wrapped_inline_content_preserves_logical_spaces_and_hard_breaks() {
    let source = "<main><p>abc<em>def</em> ghi lunch <b>longwordlongword</b><br>break</p>                  <p style='display:none'>HIDDEN</p><p>Last paragraph.</p></main>";
    let doc = Document::parse(source).unwrap();
    let at = Path::new("index.html");
    let narrow = layout::layout(&doc, 80, Path::new("."), at);
    let wide = layout::layout(&doc, 680, Path::new("."), at);
    for text in [&narrow, &wide] {
        let start = text.text_position(-1, -1).unwrap();
        let end = text.text_position(2000, text.height + 5).unwrap();
        let forward = text.select_text(start, end).unwrap();
        assert_eq!(text.select_text(end, start).unwrap(), forward);
        assert_eq!(
            forward.text,
            "abcdef ghi lunch longwordlongword\nbreak\nLast paragraph."
        );
        assert!(!forward.bounds.is_empty());
    }
    assert!(wide
        .select_text(
            wide.text_position(0, 0).unwrap(),
            narrow.text_position(3, 5).unwrap()
        )
        .is_none());
}

#[test]
fn ascii_char_extents_and_unicode_copy_follow_the_rendered_page() {
    let source = "<p>Apollo</p><p>café</p>";
    let doc = Document::parse(source).unwrap();
    let sc = layout::layout(&doc, 260, Path::new("."), Path::new("index.html"));
    let (a, style) = sc
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Text {
                text, rect, style, ..
            } if text == "Apollo" => Some((rect, style)),
            _ => None,
        })
        .unwrap();
    let p = |t: &str| {
        sc.text_position(a.x + font::measure(t, style.font), a.y + style.font / 2)
            .unwrap()
    };
    let sel = sc.select_text(p("Ap"), p("Apoll")).unwrap();
    assert_eq!(sel.text, "oll");
    assert_eq!(sel.bounds[0].w, font::measure("oll", style.font));
    let end = sc.text_position(999, sc.height + 5).unwrap();
    assert_eq!(sc.select_text(p("Apollo"), end).unwrap().text, "\ncafé");
    assert!(sc.select_text(end, end).is_none());
}

#[test]
fn no_text_point_when_page_has_only_paint() {
    let doc = Document::parse("<main style='background:red;padding:10px'></main>").unwrap();
    let sc = layout::layout(&doc, 300, Path::new("."), Path::new("index.html"));
    assert!(sc.text_position(50, 20).is_none());
}
