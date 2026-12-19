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

#[test]
fn japanese_copy_and_highlight_can_target_a_single_shaped_character() {
    let doc = Document::parse("<main style='font-size:30px'>日本語で書く</main>").unwrap();
    let s = layout::layout_viewport(&doc, 450, 280, Path::new("."), Path::new("index.html"));
    let (r, font) = s
        .ops()
        .iter()
        .find_map(|op| match op {
            Op::Text {
                text, rect, style, ..
            } if text == "日本語で書く" => Some((*rect, style.font)),
            _ => None,
        })
        .unwrap();
    let x = |n: &str| r.x + font::measure(n, font);
    let start = s.text_position(x("日本"), r.y + 10).unwrap();
    let end = s.text_position(x("日本語"), r.y + 10).unwrap();
    let selection = s.select_text(start, end).unwrap();
    assert_eq!(selection.text, "語");
    assert_eq!(selection.bounds[0].w, font::measure("語", font));
    let found = s.find("語", 4);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].bounds, selection.bounds);
    assert!(found[0].bounds[0].w < r.w / 2);
}

#[test]
fn whole_page_obeys_layout_visibility_and_source_order_without_viewport_clipping() {
    use katakage::dom::Document;
    use katakage::layout::layout_viewport;
    use std::path::Path;
    let sc=layout_viewport(&Document::parse("<main><h1>朝</h1><p>First<span>Word</span></p><details><summary>More</summary><p>Folded</p></details><div hidden>Not painted</div><div style='display:none'>Not paintable</div><p aria-hidden='true'>Visible ink</p><p style='margin-top:500px' dir=rtl>שלום</p></main>").unwrap(),300,160,Path::new("."),Path::new("index.html"));
    let selected = sc.select_all_text().unwrap();
    assert_eq!(selected.text, "朝\nFirstWord\nMore\nVisible ink\nשלום");
    assert!(selected.bounds.iter().any(|r| r.y > 160));
    assert!(!selected.bounds.is_empty());
    assert!(sc.find("Not painted", 1).is_empty());
    let sc = layout_viewport(
        &Document::parse("<body><div hidden='hidden'>Unseen</div></body>").unwrap(),
        300,
        160,
        Path::new("."),
        Path::new("index.html"),
    );
    assert!(sc.select_all_text().is_none());
}

#[test]
fn words_follow_visible_ink_across_inline_runs_without_selecting_empty_space() {
    let doc=Document::parse("<main style='font-family:serif;font-size:20px'><p>graph<em>ite</em> cafe&#x301; שלום can't.</p><p style='margin-top:110px'>last</p></main>").unwrap();
    let sc = layout::layout_viewport(&doc, 420, 290, Path::new("."), Path::new("index.html"));
    let grab = |needle: &str| {
        let found = sc.find(needle, 1);
        let b = found[0].bounds[0];
        sc.word_at(b.x + b.w / 2, b.y + b.h / 2).unwrap()
    };
    assert_eq!(grab("ite").text, "graphite");
    assert_eq!(grab("caf").text, "cafe\u{301}");
    assert_eq!(grab("שלום").text, "שלום");
    assert_eq!(grab("can").text, "can't");
    assert_eq!(grab(".").text, ".");
    assert!(sc.word_at(410, 90).is_none());
    assert!(sc.word_at(-20, -20).is_none());
    assert!(grab("ite").bounds.len() >= 2);
}
