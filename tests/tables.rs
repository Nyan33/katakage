use katakage::{
    css::Color,
    dom::Document,
    layout::{layout, Op, Rect},
};
use std::path::Path;
#[test]
fn implied_tbody_caption_and_spanning_header_share_tracks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    let html="<style>table{width:300px;border-spacing:4px}th,td{padding:5px;background:#abc}caption{display:block}</style><table><caption>Records</caption><tr><th colspan=2>Name</th><tr><td>First<td>Second</table>";
    let scene = layout(&Document::parse(html).unwrap(), 360, &root, &page);
    let boxes = scene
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
    assert_eq!(boxes.len(), 3);
    assert_eq!(boxes[0].w, 300);
    assert_eq!(boxes[1].w + boxes[2].w + 4, 300);
    assert_eq!(boxes[2].x, boxes[1].w + 4);
    assert_eq!(boxes[1].y, boxes[0].y + boxes[0].h + 4);
    assert!(scene
        .ops()
        .iter()
        .any(|op| matches!(op,Op::Text{text,..} if text=="Records")));
}
