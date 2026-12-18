use katakage::{dom::Document, layout::layout, paint::Surface};
use std::path::Path;
#[test]
fn alpha_coverage_paints_rounded_edge_and_keeps_stroke_around_content() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    let html="<style>body{background:#fff}section{border:3px solid #000;background:#abc;width:90px;padding:8px;box-sizing:border-box;border-radius:12px}p{margin:0}</style><section><p>word</p></section>";
    let scene = layout(&Document::parse(html).unwrap(), 120, &root, &page);
    let image = Surface::render(&scene, 75, 0);
    let pix = |x: usize, y: usize| &image.bytes[(y * 120 + x) * 3..(y * 120 + x + 1) * 3];
    assert_eq!(pix(0, 0), [255, 255, 255]);
    assert_eq!(pix(44, 0), [0, 0, 0]);
    assert_eq!(pix(70, 13), [170, 187, 204]);
    assert!(image
        .bytes
        .chunks_exact(3)
        .any(|p| p[0] == p[1] && p[1] == p[2] && (20..230).contains(&p[0])));
}
