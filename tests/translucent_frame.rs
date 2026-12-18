use katakage::{
    css::Color,
    dom::Document,
    layout::{self, Op, Rect, Scene},
    paint::Surface,
};
use std::path::Path;
fn parse(html: &str) -> Scene {
    let d = Document::parse(html).unwrap();
    layout::layout_viewport(&d, 380, 200, Path::new("."), Path::new("index.html"))
}
fn ink(s: &Scene, col: Color) -> Rect {
    s.ops()
        .iter()
        .find_map(|op| match op {
            Op::Rect(r, c) | Op::Translucent(r, c, _) if *c == col => Some(*r),
            Op::Frame {
                rect,
                fill: Some(c),
                ..
            } if *c == col => Some(*rect),
            _ => None,
        })
        .unwrap()
}
fn pixel(s: &Surface, x: i32, y: i32) -> [u8; 3] {
    let at = (y as usize * s.width + x as usize) * 3;
    s.bytes[at..at + 3].try_into().unwrap()
}
#[test]
fn nested_srgb_brushes_composite_and_background_shorthand_respects_importance() {
    let sc=parse("<style>main{width:120px;height:80px;background-color:rgba(255,0,0,.5)!important;background:lime}section{width:50px;height:30px;background:rgb(0 0 255 / 50%)}</style><main><section></section></main>");
    let red = ink(&sc, Color(255, 0, 0));
    let blue = ink(&sc, Color(0, 0, 255));
    let f = Surface::render(&sc, 200, 0);
    assert_eq!(pixel(&f, red.x + 75, red.y + 8), [255, 127, 127]);
    assert_eq!(pixel(&f, blue.x + 8, blue.y + 8), [127, 63, 191]);
}
#[test]
fn translucent_body_propagates_to_the_canvas_once_and_coats_the_viewport() {
    let sc = parse("<body style='background:rgb(255 0 0 / 50%)'><p>Local</p>");
    let f = Surface::render(&sc, 200, 0);
    assert_eq!(pixel(&f, 0, 0), [255, 127, 127]);
    assert_eq!(pixel(&f, 260, 120), [255, 127, 127]);
}
#[test]
fn translucent_css_stroke_reveals_its_own_background_and_text_alpha_inherits() {
    let sc=parse("<main style='width:120px;height:68px;background:red;border:8px solid rgba(0, 0, 255, .5)'></main>    <article style='color:rgba(0 0 0 / .5);font-size:30px'><p>Faded ink</p></article>");
    let red = ink(&sc, Color(255, 0, 0));
    let f = Surface::render(&sc, 200, 0);
    assert_eq!(pixel(&f, red.x + 30, red.y + 3), [127, 0, 128]);
    assert_eq!(pixel(&f, red.x + 30, red.y + 25), [255, 0, 0]);
    let dark = f
        .bytes
        .chunks_exact(3)
        .skip((red.y + red.h + 2) as usize * f.width)
        .filter(|p| p[0] == p[1] && p[1] == p[2])
        .map(|p| p[0])
        .min()
        .unwrap();
    assert!((127..145).contains(&dark), "{dark}");
}
