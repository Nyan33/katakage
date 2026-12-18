use katakage::{
    dom::Document,
    layout::{layout, Op},
    paint::Surface,
};
use std::path::Path;
fn fixture() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/index.html")
        .canonicalize()
        .unwrap()
}
#[test]
fn scrolled_strip_and_extreme_offset() {
    let p = fixture();
    let d=Document::parse("<style>p{margin:0;line-height:24px}body{background:#aaa}</style><body><p>one</p><p>two</p><p>three</p><p>four</p><p>five</p></body>").unwrap();
    let sc = layout(&d, 150, p.parent().unwrap(), &p);
    let full = Surface::render(&sc, sc.height, 0);
    let slice = Surface::render(&sc, 36, 13);
    assert_eq!(slice.bytes, full.bytes[13 * 150 * 3..49 * 150 * 3]);
    let bottom = Surface::render(&sc, 36, i32::MAX);
    assert_eq!(bottom.bytes, full.bytes[full.bytes.len() - 36 * 150 * 3..]);
}
#[test]
fn missing_image_falls_back_to_alt_and_hidden_nodes_stay_hidden() {
    let p = fixture();
    let d=Document::parse("<style>.ghost{display:none}</style><div class='ghost'>secret</div><img src='absent.ppm' alt='Missing picture'>").unwrap();
    let sc = layout(&d, 450, p.parent().unwrap(), &p);
    assert_eq!(sc.warnings.len(), 1);
    let words: Vec<_> = sc
        .ops()
        .iter()
        .filter_map(|o| {
            if let Op::Text { text, .. } = o {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(words, ["Missing", "picture"]);
}
#[test]
fn cli_rejects_bad_map_before_overwriting_output() {
    use std::{fs, process::Command};
    let p = fixture();
    let dir = std::env::temp_dir().join(format!("katakage-cli-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let png = dir.join("frame.png");
    fs::write(&png, b"keep").unwrap();
    let bad = dir.join("source.html");
    fs::write(&bad, b"keep this too").unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_katakage"))
        .arg(p)
        .arg("--out")
        .arg(&png)
        .arg("--map")
        .arg(&bad)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert_eq!(fs::read(&png).unwrap(), b"keep");
    assert_eq!(fs::read(&bad).unwrap(), b"keep this too");
    fs::remove_file(png).unwrap();
    fs::remove_file(bad).unwrap();
    fs::remove_dir(dir).unwrap();
}
