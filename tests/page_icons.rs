use katakage::view::{PageIcon, View};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
struct Lab(PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn rgba(icon: &PageIcon, x: u32, y: u32) -> &[u8] {
    let n = 4 * (y * icon.side() + x) as usize;
    &icon.rgba()[n..n + 4]
}
fn svg(color: &str, width: u32) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='20'><rect width='{width}' height='20' fill='{color}'/></svg>")
}
#[test]
fn explicit_local_icons_follow_navigation_and_do_not_escape_the_document_root() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let lab =
        Lab(std::env::temp_dir().join(format!("katakage-icons-{}-{nonce}", std::process::id())));
    let root = lab.0.join("root");
    fs::create_dir_all(&root).unwrap();
    fs::write(lab.0.join("outside.svg"), svg("#ff0000", 40)).unwrap();
    fs::write(root.join("inside.svg"), svg("#842143", 40)).unwrap();
    fs::write(root.join("big.svg"), svg("#ff0000", 513)).unwrap();
    fs::write(root.join("index.html"), "        <title>Icons</title>        <link rel='Shortcut ICON' href='inside.svg'>        <link rel='icon' href='big.svg'>        <link rel='icon' href='../outside.svg'>        <link rel='icon' href='https://invalid.invalid/outside.svg'>        <link rel='icon' href='inside.svg#missing'>        <p>Body</p><link rel='icon' href='missing.svg'>        <a href='other.html'>next</a>"
    ).unwrap();
    fs::write(root.join("other.html"), "<h1>Other</h1>").unwrap();
    let mut view = View::open_in(&root, Path::new("index.html")).unwrap();
    let icon = view.page.icon().unwrap();
    assert_eq!(rgba(icon, 0, 0), [0; 4]);
    assert_eq!(rgba(icon, 23, 23), [0x84, 0x21, 0x43, 255]);
    assert_eq!(icon.rgba().len(), (4 * icon.side() * icon.side()) as usize);
    view.follow("other.html").unwrap();
    assert!(view.page.icon().is_none());
    fs::write(root.join("inside.svg"), svg("#233344", 40)).unwrap();
    view.back().unwrap();
    assert_eq!(
        rgba(view.page.icon().unwrap(), 23, 23),
        [0x23, 0x33, 0x44, 255]
    );
}

#[test]
fn png_icons_keep_alpha_and_missing_icons_have_no_conventional_fallback() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let lab = Lab(std::env::temp_dir().join(format!(
        "katakage-icon-alpha-{}-{nonce}",
        std::process::id()
    )));
    fs::create_dir(&lab.0).unwrap();
    let file = std::fs::File::create(lab.0.join("favicon.png")).unwrap();
    let mut encoder = png::Encoder::new(file, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[40, 50, 60, 65, 130, 140, 150, 155])
        .unwrap();
    writer.finish().unwrap();
    let page = lab.0.join("index.html");
    fs::write(&page, "<title>Without icon</title>").unwrap();
    let mut view = View::open(&page).unwrap();
    assert!(view.page.icon().is_none());
    fs::write(
        &page,
        "<link rel='icon' href='favicon.png'><h1>With icon</h1>",
    )
    .unwrap();
    view.reload().unwrap();
    let icon = view.page.icon().unwrap();
    assert_eq!(rgba(icon, 0, 16), [40, 50, 60, 65]);
    assert_eq!(rgba(icon, 32, 16), [130, 140, 150, 155]);
}
