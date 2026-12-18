use katakage::{
    css::Color,
    dom::Document,
    layout::{self, Op, Rect, Scene},
};
use std::path::Path;
fn make(html: &str, w: i32, h: i32) -> Scene {
    let d = Document::parse(html).unwrap();
    layout::layout_viewport(&d, w, h, Path::new("."), Path::new("index.html"))
}
fn ink(s: &Scene, col: Color) -> Rect {
    s.ops()
        .iter()
        .find_map(|op| match op {
            Op::Rect(r, c) if *c == col => Some(*r),
            Op::Frame {
                rect,
                fill: Some(c),
                ..
            } if *c == col => Some(*rect),
            _ => None,
        })
        .unwrap()
}
#[test]
fn explicit_heights_resolve_against_definite_parent_content_height() {
    let html="<main style='height:160px;padding:10px;box-sizing:border-box;background:#881122'>        <article style='height:50%;background:#119933'></article></main>        <section style='height:20px;min-height:110px;max-height:80px;background:#446677'></section>";
    let s = make(html, 600, 480);
    let a = ink(&s, Color(0x88, 0x11, 0x22));
    let b = ink(&s, Color(0x11, 0x99, 0x33));
    assert_eq!(a.h, 160);
    assert_eq!(b.y - a.y, 10);
    assert_eq!(b.h, 70);
    assert_eq!(ink(&s, Color(0x44, 0x66, 0x77)).h, 110);
}
#[test]
fn height_media_queries_use_the_logical_viewport_not_device_scale() {
    let html="<style>section{height:50vh;background:#663311}        @media (max-height:400px) and (min-width:300px){section{height:40vh;background:#336611}}        @media (min-height:600px){section{max-height:250px}}</style><section>Height</section>";
    let short = make(html, 360, 360);
    let tall = make(html, 360, 750);
    assert_eq!(ink(&short, Color(0x33, 0x66, 0x11)).h, 144);
    assert_eq!(ink(&tall, Color(0x66, 0x33, 0x11)).h, 250);
    let desktop = make(html, 260, 360);
    assert_eq!(ink(&desktop, Color(0x66, 0x33, 0x11)).h, 180);
    let d = Document::parse(html).unwrap();
    let width_only = layout::layout(&d, 360, Path::new("."), Path::new("index.html"));
    assert!(ink(&width_only, Color(0x66, 0x33, 0x11)).h < 100);
}
#[test]
fn visible_vertical_overflow_stays_in_scroll_range() {
    let html="<main style='height:28px;background:#72261a'><p>One</p><p>Two</p>        <p>Three</p><p><a href='page.html'>Four</a></p></main>";
    let s = make(html, 300, 480);
    let mb = ink(&s, Color(0x72, 0x26, 0x1a));
    let l = s.links[0].0;
    assert!(l.y > mb.y + mb.h);
    assert!(s.height >= l.y + l.h);
    assert_eq!(s.hit(l.x + 2, l.y + 2), Some("page.html"));
}
