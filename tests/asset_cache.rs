use katakage::{
    css::Color,
    layout::{Op, Scene},
    view::View,
};
use std::fs;
struct Lab(std::path::PathBuf);
impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn color(sc: Scene) -> Color {
    sc.canvas.unwrap()
}
#[test]
fn reflow_uses_the_same_static_asset_until_reload_and_new_views_are_independent() {
    let p = Lab(
        std::env::temp_dir().join(format!("katakage-two-fixture-views-{}", std::process::id()))
    );
    fs::create_dir(&p.0).unwrap();
    let page = p.0.join("index.html");
    let css = p.0.join("style.css");
    fs::write(
        &page,
        "<link rel='stylesheet' href='style.css'><h1>Local page</h1>",
    )
    .unwrap();
    fs::write(
        &css,
        "body{background:#fff} @media(max-width:350px){body{background:#abc}}",
    )
    .unwrap();
    let mut first = View::open(&page).unwrap();
    assert_eq!(color(first.layout(900)), Color(255, 255, 255));
    fs::write(&css, "body{background:#222}").unwrap();
    let second = View::open(&page).unwrap();
    assert_eq!(color(second.layout(900)), Color(34, 34, 34));
    assert_eq!(color(first.layout(285)), Color(170, 187, 204));
    first.reload().unwrap();
    let last = first.layout(285);
    assert!(last
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Rect(_, Color(34, 34, 34)))));
    assert_eq!(color(last), Color(34, 34, 34));
}
