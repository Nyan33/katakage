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

#[test]
fn static_reading_can_mirror_logical_spacing_without_moving_glyph_hit_boxes() {
    let source = r##"<style>.reading{padding-inline:5px 21px;padding-block-start:9px;text-align:left;}
       .alternate{direction:rtl} .left{direction:ltr}
       </style><section class="reading left"><a href="#left-note">Left article</a></section>
       <section class="reading alternate"><a href="#right-note">Right article</a></section>
       <p id="left-note">Left citation</p><p id="right-note">Right citation</p>"##;
    let markup = WebMarkup::parse(source).unwrap();
    let v = View::web(&markup, "Directions", Arc::new(StaticResources::default()));
    for width in [360, 720] {
        let scene = v.layout(width);
        let at = |label| scene.find(label, 1).first().unwrap().bounds[0];
        let left = at("Left article");
        let right = at("Right article");
        assert_eq!(right.x - left.x, 16);
        assert!(right.y > left.y + left.h);
        assert_eq!(scene.hit(left.x + 1, left.y + 1), Some("#left-note"));
        assert_eq!(scene.hit(right.x + 1, right.y + 1), Some("#right-note"));
    }
}

#[test]
fn responsive_web_image_uses_received_src_when_the_selected_candidate_is_unavailable() {
    let source = r#"<h1>Reading illustration</h1><picture><source media="(min-width:500px)" srcset="undelivered.svg 2x">
    <img src="owned.svg" srcset="also-undelivered.svg 1000w" sizes="500px" alt="Replacement caption"></picture>"#;
    let markup = WebMarkup::parse(source).unwrap();
    let mut assets = StaticResources::default();
    assert!(assets.add_image("owned.svg".into(), ImageMedia::Svg,
        Arc::from(br##"<svg xmlns="http://www.w3.org/2000/svg" width="104" height="52"><rect width="104" height="52" fill="#33ad74"/></svg>"##.as_slice())));
    let view = View::web(&markup, "Reading illustration", Arc::new(assets));
    for (width, density) in [(380, 1.0), (700, 1.25)] {
        let scene = view.layout_viewport_at_scale(width, 420, density);
        assert!(scene
            .ops()
            .iter()
            .any(|op| matches!(op, Op::Image(rect,_) if rect.w == 104 && rect.h == 52)));
        assert!(scene.find("Replacement caption", 1).is_empty());
        let frame = Surface::render(&scene, 420, 0);
        assert!(
            frame
                .bytes
                .chunks_exact(3)
                .filter(|pixel| *pixel == [51, 173, 116])
                .count()
                > 2_500
        );
    }
    let absent = View::web(
        &markup,
        "Reading illustration",
        Arc::new(StaticResources::default()),
    );
    assert!(!absent.layout(700).find("Replacement caption", 1).is_empty());
    assert!(absent.local_path().is_none());
}

#[test]
fn separately_parsed_imported_media_and_precedence_hold_at_real_viewport_widths() {
    use katakage::web_document::CssPiece;
    let markup = WebMarkup::parse("<link rel=stylesheet href=root.css><p class=proof>Media proof</p><p class=root>Parent controls color</p>").unwrap();
    let mut assets = StaticResources::default();
    assert!(assets.add_style_group(
        "root.css".into(),
        vec![
            CssPiece {
                source: ".proof{color:#163c90}.root{color:#e32323}".into(),
                media: Some("(min-width:500px)".into())
            },
            CssPiece {
                source: "body{color:#262228}.root{color:#125f21}".into(),
                media: None
            },
        ]
    ));
    let v = View::web(&markup, "Media", Arc::new(assets));
    for (width, color) in [
        (380, katakage::css::Color(38, 34, 40)),
        (700, katakage::css::Color(22, 60, 144)),
    ] {
        let scene = v.layout(width);
        let style = |label| {
            scene
                .ops()
                .iter()
                .find_map(|op| match op {
                    Op::Text { text, style, .. } if text == label => Some(style.color),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(style("Media"), color);
        assert_eq!(style("Parent"), katakage::css::Color(18, 95, 33));
    }
}

#[test]
fn article_infobox_spans_rows_without_overlapping_text_or_footer() {
    let source = r##"<style>
      table { width:95%; border-spacing: 5px }
      td { padding:2px }
      .successor { background:#235368 }
      figcaption { color:#9d3654 }
      </style><main><h1>Rainfall archive</h1>
      <dl><dt>Wet season</dt><dd>Long description</dd><dt>Dry season</dt><dd>Short description</dd></dl>
      <figure><p>Survey illustration</p><figcaption>Illustrated reference</figcaption></figure>
      <table><caption>Survey by district</caption>
        <thead><tr><th colspan="3">Field report</th></tr></thead>
        <tbody>
        <tr><th rowspan="0"><a href="#notes">Highland district</a><p>Restricted view of the annual record</p><p>From north notebook</p><p>Additional observation</p></th><td colspan="2">First period</td></tr>
        <tr class="successor"><td>June period</td><td>June measure</td></tr>
        </tbody>
        <tbody><tr><td>Plains district</td><td>Final period</td><td>Final measure</td></tr></tbody>
      </table>
      <p id="notes">See notes after table</p></main>"##;
    let markup = WebMarkup::parse(source).unwrap();
    let view = View::web(
        &markup,
        "Rainfall archive",
        Arc::new(StaticResources::default()),
    );
    for width in [340, 620] {
        let s = view.layout(width);
        let at = |text| {
            s.find(text, 1)
                .first()
                .unwrap_or_else(|| panic!("missing {text}"))
                .bounds[0]
        };
        let left = at("Highland");
        let p2 = at("June period");
        let v2 = at("June measure");
        let below = at("Plains");
        assert!(at("Wet season").y < at("Long description").y);
        assert!(at("Wet season").x < at("Long description").x);
        assert!(at("Survey illustration").y < at("Illustrated reference").y);
        assert!(at("Survey by district").y < at("Field report").y);
        assert!(left.x < p2.x && p2.x < v2.x);
        assert!(left.y < p2.y && p2.y < below.y);
        assert!(at("Additional observation").y < below.y);
        assert!(below.x < p2.x, "rowspan must not leak into the next tbody");
        assert!(at("See notes after table").y > below.y);
        assert_eq!(s.hit(left.x + 2, left.y + 2), Some("#notes"));
        let drawn = Surface::render(&s, s.height, 0);
        assert!(
            drawn
                .bytes
                .chunks_exact(3)
                .filter(|rgb| *rgb == [35, 83, 104])
                .count()
                > 200
        );
        let row_ink = s
            .ops()
            .iter()
            .position(|o| matches!(o, Op::Rect(_, katakage::css::Color(35, 83, 104))))
            .unwrap();
        let link_ink = s
            .ops()
            .iter()
            .position(|o| matches!(o, Op::Text{text,..} if text == "Highland"))
            .unwrap();
        assert!(
            row_ink < link_ink,
            "later opaque row must paint behind a spanning cell"
        );
    }
}

#[test]
fn inline_footnotes_and_formula_indices_use_their_own_baselines() {
    let source = r##"<style> .raise {vertical-align:super;font-size:12px}
        .stay {vertical-align:baseline;font-size:14px} .thumb {vertical-align:sub}
        </style><main><p>Lead<sup><a href="#references">[3]</a></sup> H<sub>2</sub>O
        <span class=raise>Top</span> <sup class=stay>Plain</sup>
        <img class=thumb src="dot.svg" width=15 height=12 alt="Marker"> <small>Note</small>.</p>
        <p id="references">Citation</p></main>"##;
    let markup = WebMarkup::parse(source).unwrap();
    let mut resources = StaticResources::default();
    assert!(resources.add_image(
        "dot.svg".into(),
        ImageMedia::Svg,
        Arc::from(
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="15" height="12">
            <rect width="15" height="12" fill="#33ad74"/></svg>"##
                .as_slice()
        )
    ));
    let view = View::web(&markup, "Notes", Arc::new(resources));
    let sc = view.layout(700);
    let at = |label| {
        sc.ops()
            .iter()
            .find_map(|op| match op {
                Op::Text {
                    text,
                    baseline,
                    rect,
                    style,
                    ..
                } if text == label => Some((*baseline, *rect, style.font)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing readable text {label}"))
    };
    let lead = at("Lead");
    let foot = at("[3]");
    let formula = at("2");
    let raised = at("Top");
    let plain = at("Plain");
    let citation = at("Citation");
    assert!(foot.0 < lead.0 && foot.2 < lead.2);
    assert!(formula.0 > lead.0 && formula.2 < lead.2);
    assert!(raised.0 < lead.0 && plain.0 == lead.0);
    assert!(citation.0 > formula.0 && formula.1.y + formula.1.h <= citation.1.y);
    assert!(sc
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Image(rect,_) if rect.y + rect.h > lead.0)));
    let foot_rect = foot.1;
    assert_eq!(
        sc.hit(foot_rect.x + 1, foot_rect.y + 1),
        Some("#references")
    );
    assert_eq!(sc.find("[3]", 1)[0].bounds[0], foot_rect);
}

#[test]
fn guarded_web_paint_keeps_exact_pixels_or_returns_no_surface() {
    use katakage::paint::PaintFailure;
    use std::sync::atomic::{AtomicBool, Ordering};
    let normal =
        WebMarkup::parse("<main style='background:#37577f'><h1>Owned paint</h1></main>").unwrap();
    let plain = View::web(&normal, "Owned paint", Arc::new(StaticResources::default())).layout(760);
    let canceled = AtomicBool::new(false);
    let expected = Surface::render_at_scale(&plain, 530, 0, 1.25);
    let actual = Surface::render_while_current(&plain, 530, 0, 1.25, &canceled).unwrap();
    assert_eq!(actual.bytes, expected.bytes);
    canceled.store(true, Ordering::Release);
    assert!(matches!(
        Surface::render_while_current(&plain, 530, 0, 1.25, &canceled),
        Err(PaintFailure::Superseded)
    ));
    canceled.store(false, Ordering::Release);
    let source = "<div style='background-color:rgba(31,59,80,0.2)'>".repeat(90)
        + "<div style='height:700px'>A benign overlapping layer fixture</div>"
        + &"</div>".repeat(90);
    let dense = WebMarkup::parse(&source).unwrap();
    let view = View::web(
        &dense,
        "Layer coverage",
        Arc::new(StaticResources::default()),
    );
    let laid = view.layout_while_current(800, 560, 1.0, &canceled).unwrap();
    assert!(!laid.find("benign overlapping layer fixture", 1).is_empty());
    assert!(matches!(
        Surface::render_while_current(&laid, 560, 0, 1.0, &canceled),
        Err(PaintFailure::BudgetExceeded)
    ));
}

#[test]
fn web_layout_budget_returns_no_partial_scene_or_selection() {
    use std::sync::atomic::AtomicBool;
    let input = format!("<h1>Heading</h1><p>{}</p>", "Stand".repeat(7300));
    let markup = WebMarkup::parse(&input).unwrap();
    let v = View::web(
        &markup,
        "Layout receipt",
        Arc::new(StaticResources::default()),
    );
    let live = AtomicBool::new(false);
    assert!(matches!(
        v.layout_while_current(480, 360, 1., &live),
        Err(katakage::layout::LayoutFailure::BudgetExceeded)
    ));
    let cancel = AtomicBool::new(true);
    assert!(matches!(
        v.layout_while_current(480, 360, 1., &cancel),
        Err(katakage::layout::LayoutFailure::Superseded)
    ));
    let fallback = v.layout(480);
    assert!(
        fallback.web_limit_exceeded() && fallback.ops().is_empty() && fallback.links.is_empty()
    );
    assert!(fallback.find("Heading", 1).is_empty());
}
