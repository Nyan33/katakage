use katakage::{
    layout::Op,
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

#[test]
fn an_owned_static_article_keeps_references_layout_and_selector_order() {
    // Encyclopedia-shaped, but wholly synthetic: no Wikipedia dependency,
    // copy, request, or assertion about actual public-site compatibility.
    let html = r##"<!doctype html><html lang="en-GB"><title>Wind Archive</title>
      <link rel="stylesheet" href="reading.css">
      <main class="reading"><h1>Wind Archive</h1>
      <section><h2 id="measurements">Measurements</h2>
      <p class="annotation">Observed data</p>
      <div class="summary" data-unit="WX-1850-summary">North slope</div>
      <figure><img src="ridge.svg" width="92" height="51" alt="The ridge">
      <figcaption class="map-caption">Ridge survey</figcaption></figure>
      <table class="data"><caption>Records</caption>
        <tr><th>Season</th><th>Mean speed</th></tr>
        <tr><td>Winter</td><td>17 knots</td></tr>
      </table>
      <p><a href="#references">See references</a> <a class="source" href="tables.html">Read records</a></p>
      </section>
      <section><h2 id="references">References</h2><ol><li>Station archive</li></ol></section>
      </main></html>"##;
    let css = r##"html { background:#243243; color:#ece6ee }
      html[lang|="EN" i] h2 + .annotation { color:#b79aaa; }
      h2 ~ .summary[data-unit^="wx" i][data-unit*="1850"][data-unit$="-summary"] {color:#b6dafe}
      .source:any-link {color:#a9d194}
      .map-caption { color:#d5a89a; display:block }
      @media (max-width:500px) { h2 ~ .summary { color:#ffe198 !important } }
      .data tr:first-child > th { color:#ffe0e8 }"##;
    let mut assets = StaticResources::default();
    assert!(assets.add_style("reading.css".into(), Arc::from(css)));
    assert!(assets.add_image(
        "ridge.svg".into(),
        ImageMedia::Svg,
        Arc::from(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="92" height="51">
        <rect width="92" height="51" fill="#33ad74"/></svg>"##
                .as_slice()
        )
    ));
    let markup = WebMarkup::parse(html).unwrap();
    let v = View::web(&markup, "Wind Archive", Arc::new(assets));
    for (width, color) in [(420, [255, 225, 152]), (780, [182, 218, 254])] {
        let scene = v.layout(width);
        let whole = |name| {
            scene
                .find(name, 1)
                .first()
                .unwrap_or_else(|| panic!("missing {name}"))
                .bounds[0]
        };
        let head = whole("Measurements");
        let leave = whole("Station archive");
        assert!(head.y < leave.y);
        assert!(whole("Season").x < whole("Mean speed").x);
        assert!(whole("Winter").y > whole("Season").y);
        for (prefix, rgb) in [
            ("Observed", [183, 154, 170]),
            ("North", color),
            ("Read", [169, 209, 148]),
            ("Ridge", [213, 168, 154]),
        ] {
            assert!(scene.ops().iter().any(|op| matches!(op, Op::Text {text,style,..} if text.starts_with(prefix) && style.color == katakage::css::Color(rgb[0],rgb[1],rgb[2]))), "missing {prefix} color at {width}");
        }
        let frame = Surface::render(&scene, scene.height.min(1400), 0);
        assert!(
            frame
                .bytes
                .chunks_exact(3)
                .filter(|p| *p == [51, 173, 116])
                .count()
                > 350
        );
        assert!(scene.links.iter().any(|(_, href)| href == "#references"));
        assert!(scene.links.iter().any(|(_, href)| href == "tables.html"));
    }
}
