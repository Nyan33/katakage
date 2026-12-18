use katakage::{
    css::Color,
    dom::Document,
    layout::{layout, Op, Rect},
};
use std::path::Path;
#[test]
fn explicit_tracks_wrap_items_and_keep_span_pixel_exact() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    let html="<style>main{display:grid;grid-template-columns:100px 1fr 2fr;gap:10px} article{background:#abc;padding:6px} .big{grid-column:span 2}</style><main><article class='big'>First</article><article>Second</article><article>Third</article></main>";
    let s = layout(&Document::parse(html).unwrap(), 400, &root, &page);
    let b = s
        .ops()
        .iter()
        .filter_map(|op| {
            if let Op::Rect(r, Color(170, 187, 204)) = op {
                Some(*r)
            } else {
                None
            }
        })
        .collect::<Vec<Rect>>();
    assert_eq!(b.len(), 3);
    assert_eq!((b[0].x, b[1].y, b[2].x), (0, 0, 0));
    assert_eq!(b[0].x + b[0].w + 10, b[1].x);
    assert_eq!(b[1].x + b[1].w, 400);
    assert_eq!(b[2].y, b[0].h + 10);
    assert_eq!(b[2].w, 100);
}
