use katakage::{
    paint::Surface,
    view::View,
    web_document::{ImageMedia, StaticResources, WebMarkup},
};
use std::{path::Path, sync::Arc};

#[test]
fn web_view_uses_its_own_received_assets_and_has_no_local_authority() {
    // The local fixture exists and renders normally, but the web view has
    // neither its path nor authority to use it.
    let old = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/index.html");
    assert!(View::open(&old).is_ok());
    let html = r#"<title>In-memory Article</title><link rel=stylesheet href="article.css">
      <link rel=stylesheet href="missing.css"><h1>Read this article</h1>
      <img width="80" height="50" src="plate.svg" alt="Plate">
      <a href="index.html">A textual link</a>"#;
    let mut assets = StaticResources::default();
    assets.add_style(
        "article.css".into(),
        Arc::from("html { background: #193653; }"),
    );
    assets.add_image("plate.svg".into(), ImageMedia::Svg,
        Arc::from(br##"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="50"><rect width="80" height="50" fill="#33ad74"/></svg>"##.as_slice()));
    let markup = WebMarkup::parse(html).unwrap();
    let mut page = View::web(&markup, "Example test URL", Arc::new(assets));
    assert!(page.local_location().is_none());
    assert!(page.local_path().is_none());
    assert!(page.local_root().is_none());
    assert!(page.page.icon().is_none());
    assert!(page.page.application_name().is_none());
    assert!(page.snapshot_disclosures().is_none() && page.snapshot_choices().is_none());
    assert!(page.follow("index.html").is_err());
    assert!(page.reload().is_err());
    assert!(page.back().is_err() && page.forward().is_err());
    let scene = page.layout(420);
    assert!(!scene.find("Read this article", 2).is_empty());
    assert!(scene
        .warnings
        .iter()
        .any(|w| w == "Unavailable stylesheet: missing.css"));
    assert!(scene.links.iter().any(|(_, href)| href == "index.html"));
    let frame = Surface::render(&scene, 200, 0);
    for expected in [[25, 54, 83], [51, 173, 116]] {
        assert!(
            frame
                .bytes
                .chunks_exact(3)
                .filter(|p| *p == expected)
                .count()
                > 200,
            "received CSS and SVG must produce their distinct rendered pixels"
        );
    }
}
