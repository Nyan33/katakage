use katakage::{
    css::Color,
    dom::Document,
    layout,
    paint::{ScrollPaint, Surface},
};
use std::path::Path;
fn book() -> layout::Scene {
    let source=format!("<style>body{{background:#eee5df}}.card{{border-radius:11px;background:rgba(132,75,97,.31);border:1px solid rgba(42,40,47,.87);margin:2px;padding:4px}}p{{margin:2px}}</style>{}",
        "<section class='card'><p>Local note: 日本語, crème.</p><p><a href='study.html'>Read detail</a> <img src='lightwell.ppm' width='38' alt='Arcade'></p></section>".repeat(100));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    layout::layout_viewport(&Document::parse(&source).unwrap(), 269, 139, &root, &page)
}
#[test]
fn replacing_a_scroll_strip_is_byte_equal_to_a_full_frame_with_text_images_and_alpha() {
    let sc = book();
    assert!(sc.ops().len() > 256);
    for scale in [0.75, 1.00, 1.25, 1.50, 2.0] {
        let mut frame = Surface::render_at_scale(&sc, 139, 0, scale);
        assert!(
            matches!(frame.scroll_to(&sc,4),ScrollPaint::Reused{repainted_rows} if repainted_rows==(4.*scale) as usize)
        );
        let full = Surface::render_at_scale(&sc, 139, 4, scale);
        assert_eq!(frame.bytes, full.bytes, "scale {scale}, first strip");
        for off in [
            8,
            7,
            11,
            12,
            16,
            255,
            256,
            257,
            260,
            261,
            40,
            24,
            16,
            12,
            8,
            4,
            0,
            0,
            i32::MAX,
            -10,
        ] {
            let update = frame.scroll_to(&sc, off);
            let fresh = Surface::render_at_scale(&sc, 139, off, scale);
            if frame.bytes != fresh.bytes {
                let mut diff = frame
                    .bytes
                    .chunks_exact(3)
                    .zip(fresh.bytes.chunks_exact(3))
                    .enumerate()
                    .filter(|(_, (a, b))| a != b);
                let first = diff
                    .by_ref()
                    .take(6)
                    .map(|(i, (a, b))| (i % frame.width, i / frame.width, a, b))
                    .collect::<Vec<_>>();
                let remaining = diff.count();
                panic!("different pixels: {scale}x off={off}, {update:?}; first {first:?}, another {remaining}");
            }
        }
    }
}
#[test]
fn phase_shift_overlay_and_changed_layout_fall_back_without_stale_pixels() {
    let mut sc = book();
    let mut frame = Surface::render_at_scale(&sc, 139, 0, 1.25);
    assert_eq!(frame.scroll_to(&sc, 1), ScrollPaint::Full);
    let matches = sc.find("Local note", 4);
    frame.highlight(&matches, sc.height, 1);
    assert_eq!(frame.scroll_to(&sc, 5), ScrollPaint::Full);
    assert_eq!(
        frame.bytes,
        Surface::render_at_scale(&sc, 139, 5, 1.25).bytes
    );
    assert_eq!(frame.scroll_to(&sc, 5), ScrollPaint::Unchanged);
    sc.canvas = Some(Color(15, 28, 40));
    assert_eq!(frame.scroll_to(&sc, 9), ScrollPaint::Full);
    assert_eq!(
        frame.bytes,
        Surface::render_at_scale(&sc, 139, 9, 1.25).bytes
    );
    let other = book();
    assert_eq!(frame.scroll_to(&other, 13), ScrollPaint::Full);
    assert_eq!(
        frame.bytes,
        Surface::render_at_scale(&other, 139, 13, 1.25).bytes
    );
}
