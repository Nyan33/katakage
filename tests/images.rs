use katakage::{
    dom::Document,
    layout::{layout, Op},
    paint::Surface,
};
use std::path::Path;
#[test]
fn png_with_alpha_composites_in_the_cpu_frame() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/workbench")
        .canonicalize()
        .unwrap();
    let d=Document::parse("<style>body{background:#0000ff}</style><img src='alpha-pixels.png' width='30' height='10'>").unwrap();
    let sc = layout(&d, 40, &root, &root.join("index.html"));
    assert!(sc.warnings.is_empty());
    assert!(sc
        .ops()
        .iter()
        .any(|op| matches!(op,Op::Image(_,im) if im.width==3&&im.height==1)));
    let rgba = Surface::render(&sc, 10, 0).bytes;
    let px = |x: usize| &rgba[x * 3..x * 3 + 3];
    assert_eq!(px(5), [255, 0, 0]);
    assert_eq!(px(15), [0, 128, 127]);
    assert_eq!(px(25), [0, 0, 255]);
    assert_eq!(px(37), [0, 0, 255]);
}

#[test]
fn jpeg_decodes_to_expected_local_pixels() {
    use katakage::resource::Image;
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench/codec-test.jpg");
    let im = Image::load(&p).unwrap();
    assert_eq!((im.width, im.height), (16, 12));
    let near =
        |actual: &[u8], exp: [u8; 3]| actual.iter().zip(exp).all(|(&x, y)| x.abs_diff(y) <= 4);
    let px = |x: usize, y: usize| &im.rgb[(y * 16 + x) * 3..(y * 16 + x + 1) * 3];
    assert!(near(px(2, 7), [196, 72, 98]));
    assert!(near(px(14, 7), [43, 37, 44]));
}

#[test]
fn svg_renders_vector_but_does_not_resolve_any_nested_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/workbench")
        .canonicalize()
        .unwrap();
    let d = Document::parse("<style>body{background:#fff}</style><img src='diagram.svg'>").unwrap();
    let scene = layout(&d, 180, &root, &root.join("index.html"));
    assert!(scene.warnings.is_empty());
    let rgb = Surface::render(&scene, 96, 0).bytes;
    let px = |x: usize, y: usize| &rgb[(y * 180 + x) * 3..(y * 180 + x + 1) * 3];
    assert_eq!(px(159, 95), [255, 255, 255]);
    assert_eq!(px(30, 50), [40, 35, 38]);
    assert_eq!(px(100, 20), [166, 52, 89]);
}
