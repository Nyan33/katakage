use katakage::{
    css::Color,
    dom::Document,
    layout::{layout, Op},
    resource,
};
use std::path::Path;
#[test]
fn local_styles_are_cascaded_in_document_order_and_print_is_ignored() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .canonicalize()
        .unwrap();
    let p = root.join("workbench/index.html");
    let d = Document::parse(&resource::text(&p, 2_000_000).unwrap()).unwrap();
    let s = layout(&d, 500, &root, &p);
    assert!(s.warnings.is_empty());
    assert_eq!(s.canvas, Some(Color(232, 223, 214)));
    assert!(s
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Rect(_, Color(246, 240, 233)))));
    assert!(s.ops().iter().any(|op|matches!(op,Op::Text{text,style,..} if text=="Local" && style.color==Color(132,33,67) && style.font==14)));
}
#[test]
fn remote_and_room_escape_css_are_not_loaded() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/workbench")
        .canonicalize()
        .unwrap();
    let d=Document::parse("<link rel='stylesheet' href='https://example.com/a.css'><link rel='stylesheet' href='../../Cargo.toml'><p>works</p>").unwrap();
    let s = layout(&d, 500, &root, &root.join("index.html"));
    assert_eq!(s.warnings.len(), 2);
    assert!(s
        .ops()
        .iter()
        .any(|op| matches!(op,Op::Text{text,..} if text=="works")));
}

#[test]
fn actual_areas_change_on_media_breakpoint() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/workbench")
        .canonicalize()
        .unwrap();
    let p = root.join("index.html");
    let d = Document::parse(&resource::text(&p, 2_000_000).unwrap()).unwrap();
    let wide = layout(&d, 500, &root, &p);
    let narrow = layout(&d, 420, &root, &p);
    let box_color = |sc: &katakage::layout::Scene| {
        sc.ops().iter().find_map(|op| match op {
            Op::Rect(_, c @ Color(246, 240, 233)) | Op::Rect(_, c @ Color(250, 234, 240)) => {
                Some(*c)
            }
            _ => None,
        })
    };
    let headline = |sc: &katakage::layout::Scene| {
        sc.ops().iter().find_map(|op| match op {
            Op::Text { text, style, .. } if text == "Local" && style.font > 20 => Some(style.font),
            _ => None,
        })
    };
    assert_eq!(box_color(&wide), Some(Color(246, 240, 233)));
    assert_eq!(box_color(&narrow), Some(Color(250, 234, 240)));
    assert_eq!(headline(&wide), Some(42));
    assert_eq!(headline(&narrow), Some(30));
}
