use katakage::{
    dom::Document,
    layout::{layout_viewport_at_scale, Op},
    view::View,
};
use std::path::Path;
fn frames(html: &str, w: i32, z: f32) -> Vec<(usize, i32, i32)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    let d = Document::parse(html).unwrap();
    let s = layout_viewport_at_scale(&d, w, 300, z, &root, &root.join("picture.html"));
    s.ops()
        .iter()
        .filter_map(|op| match op {
            Op::Image(r, img) => Some((img.width, r.w, r.h)),
            _ => None,
        })
        .collect()
}
#[test]
fn picture_reselects_on_width_and_density_without_doubling_css_size() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    let v = View::open_in(&root, &root.join("picture.html")).unwrap();
    let inspect = |w, z| {
        let s = v.layout_viewport_at_scale(w, 330, z);
        assert!(s.warnings.is_empty());
        assert!(s.has_responsive_images());
        s.ops()
            .iter()
            .find_map(|op| match op {
                Op::Image(r, img) => Some((img.width, img.height, r.w, r.h)),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(inspect(400, 1.), (200, 140, 200, 140));
    assert_eq!(inspect(400, 1.5), (400, 280, 200, 140));
    assert_eq!(inspect(600, 2.), (540, 160, 540, 160));
    assert_eq!(inspect(400, 1.), (200, 140, 200, 140));
}
#[test]
fn source_order_type_and_img_fallback_are_bounded_by_the_selected_folder() {
    let html="<picture><source type='image/avif' srcset='does-not-exist.avif'><source media='print' srcset='does-not-exist.png'><source type='image/svg+xml' media='(max-width:350px)' srcset='reading-images/porch-close.svg'><img src='codec-test.jpg'><source srcset='reading-images/porch-wide.svg'></picture>";
    assert_eq!(frames(html, 351, 1.)[0].0, 16);
    assert_eq!(frames(html, 350, 2.)[0].0, 200);
    assert_eq!(
        frames(
            "<img src='codec-test.jpg' srcset='reading-images/porch-close-2x.svg 2x'>",
            300,
            1.
        )[0]
        .0,
        16
    );
    assert_eq!(
        frames(
            "<img src='codec-test.jpg' srcset='reading-images/porch-close-2x.svg 2x'>",
            300,
            2.
        )[0],
        (400, 200, 140)
    );
    assert_eq!(
        frames(
            "<img src='codec-test.jpg' srcset='not-a-file 100w, missing 2x'>",
            300,
            2.
        )[0]
        .0,
        16
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    let d=Document::parse("<picture><source srcset='../unselected.svg'><img src='codec-test.jpg' alt='Unavailable porch'></picture>").unwrap();
    let s = layout_viewport_at_scale(&d, 500, 300, 1., &root, &root.join("picture.html"));
    assert!(s.ops().iter().all(|op| !matches!(op, Op::Image(_, _))));
    assert_eq!(s.find("Unavailable porch", 2).len(), 1);
}
#[test]
fn width_candidates_use_sizes_and_requested_density_not_the_native_window_width() {
    let html="<img src='codec-test.jpg' sizes='(max-width:400px) 25vw, 250px' srcset='reading-images/porch-close.svg 200w, reading-images/porch-close-2x.svg 400w, reading-images/porch-wide.svg 540w'>";
    assert_eq!(frames(html, 320, 1.)[0], (200, 80, 56));
    assert_eq!(frames(html, 320, 3.)[0], (400, 80, 56));
    assert_eq!(frames(html, 700, 1.)[0], (400, 250, 175));
    assert_eq!(frames(html, 700, 2.)[0], (540, 250, 74));
}

#[test]
fn unchanged_plain_document_does_not_need_reflow_only_for_screen_density() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    for html in ["<p>Text only</p>", "<img src='codec-test.jpg'>"] {
        let doc = Document::parse(html).unwrap();
        let sc = layout_viewport_at_scale(&doc, 320, 250, 1., &dir, &dir.join("picture.html"));
        assert!(!sc.has_responsive_images());
    }
}

#[test]
fn same_width_new_height_reselects_both_local_art_and_stylesheet() {
    use katakage::css::Color;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let v = View::open_in(&root, &root.join("viewport-test.html")).unwrap();
    let state = |h| {
        let s = v.layout_viewport(480, h);
        assert!(s.warnings.is_empty());
        let img = s.ops().iter().find_map(|op| match op {
            Op::Image(_, im) => Some(im.width),
            _ => None,
        });
        (s.canvas, img)
    };
    assert_eq!(state(480), (Some(Color(238, 227, 203)), Some(200)));
    assert_eq!(state(400), (Some(Color(238, 227, 203)), Some(540)));
    assert_eq!(state(320), (Some(Color(186, 207, 216)), Some(540)));
    assert_eq!(state(620), (Some(Color(238, 227, 203)), Some(200)));
}
