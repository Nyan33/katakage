use katakage::{dom::Document, layout, paint::Surface};
use std::path::Path;
fn sample(frame: &Surface, x: i32, y: i32) -> &[u8] {
    let i = (y as usize * frame.width + x as usize) * 3;
    &frame.bytes[i..i + 3]
}
fn scene(html: &str, width: i32) -> layout::Scene {
    let dom = Document::parse(html).unwrap();
    layout::layout(&dom, width, Path::new("."), Path::new("index.html"))
}
#[test]
fn different_dpi_rasterizes_new_pixels_without_reflow() {
    let sc = scene("<p><a href='next.html'>Pixel control</a></p>", 360);
    let links = sc.links.clone();
    let one = Surface::render(&sc, 120, 0);
    let two = Surface::render_at_scale(&sc, 120, 0, 2.0);
    let frac = Surface::render_at_scale(&sc, 120, 0, 1.25);
    assert_eq!((two.width, two.height), (720, 240));
    assert_eq!((frac.width, frac.height), (450, 150));
    assert_eq!(two.device_scale(), 2.0);
    assert_eq!(one.bytes, Surface::render_at_scale(&sc, 120, 0, 1.0).bytes);
    assert_eq!(
        one.bytes,
        Surface::render_at_scale(&sc, 120, 0, f32::NAN).bytes
    );
    assert_eq!(sc.links, links);
    let changed = (0..120).any(|y| {
        (0..145).any(|x| {
            let c = sample(&one, x, y);
            [
                sample(&two, x * 2, y * 2),
                sample(&two, x * 2 + 1, y * 2),
                sample(&two, x * 2, y * 2 + 1),
                sample(&two, x * 2 + 1, y * 2 + 1),
            ]
            .iter()
            .any(|other| *other != c)
        })
    });
    assert!(
        changed,
        "HiDPI must not just nearest-neighbour scale a 1x image"
    );
}

#[test]
fn find_and_selection_use_scaled_positions_after_logical_scroll() {
    let html = format!(
        "{}<p>Needle</p>{}",
        "<p>before</p>".repeat(8),
        "<p>after</p>".repeat(8)
    );
    let sc = scene(&html, 290);
    let matches = sc.find("Needle", 10);
    let r = matches[0].bounds[0];
    let scroll = r.y - 20;
    let clean = Surface::render_at_scale(&sc, 96, scroll, 1.5);
    let mut find = Surface::render_at_scale(&sc, 96, scroll, 1.5);
    find.highlight(&matches, sc.height, scroll);
    assert_eq!((find.width, find.height), (435, 144));
    assert_eq!(sample(&clean, 0, 0), sample(&find, 0, 0));
    let x = ((r.x + r.w / 2) as f32 * 1.5).round() as i32;
    let y = ((r.y - scroll + r.h / 2) as f32 * 1.5).round() as i32;
    assert_ne!(sample(&clean, x, y), sample(&find, x, y));
    let a = sc.text_position(r.x, r.y + 4).unwrap();
    let b = sc.text_position(r.x + r.w, r.y + 4).unwrap();
    let selection = sc.select_text(a, b).unwrap();
    assert_eq!(selection.text, "Needle");
    let mut marked = Surface::render_at_scale(&sc, 96, scroll, 1.5);
    marked.mark_selection(&selection, sc.height, scroll);
    assert_ne!(sample(&marked, x, y), sample(&find, x, y));
}

#[test]
fn oversized_device_scale_is_limited_uniformly() {
    let sc = scene("<p>Scale</p>", 3900);
    let frame = Surface::render_at_scale(&sc, 100, 0, 3.0);
    assert_eq!(frame.width, 4096);
    assert_eq!(frame.height, 105);
    assert!((1.0..1.1).contains(&frame.device_scale()));
}
