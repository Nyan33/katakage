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
        .ops
        .iter()
        .any(|op| matches!(op, Op::Rect(_, Color(246, 240, 233)))));
    assert!(s.ops.iter().any(|op|matches!(op,Op::Text{text,style,..} if text=="Local" && style.color==Color(132,33,67) && style.font==14)));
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
        .ops
        .iter()
        .any(|op| matches!(op,Op::Text{text,..} if text=="works")));
}
