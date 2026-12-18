use katakage::{
    dom::Document,
    font::Family,
    layout::{layout_viewport, Op, Scene},
    paint::Surface,
};
use std::path::Path;

fn scene(source: &str, width: i32) -> Scene {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/workbench");
    let page = root.join("author-fonts.html");
    layout_viewport(&Document::parse(source).unwrap(), width, 470, &root, &page)
}

#[test]
fn selects_bundled_generic_fonts_in_source_order_and_cascades_through_children() {
    let document = scene(
        r#"<style>.proof {font-family: serif} .bad {font-family: serif;font-family: }
        .fallback {font-family:"Not, Installed", not-installed, MONOSPACE, serif}
        .unknown {font-family: "serif"} .invalid {font-family:'unclosed, monospace}</style>
        <main class="proof"><p>Inherited</p><p class="fallback">Code</p>
        <p class="unknown">Default</p><p class="bad">Unchanged</p>
        <p class="invalid">Retained</p><p style="font-family: initial">Initial</p></main>"#,
        640,
    );
    let styles = document
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { text, style, .. } => Some((text.as_str(), style.font_family)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        styles,
        [
            ("Inherited", Family::Serif),
            ("Code", Family::Monospace),
            ("Default", Family::SansSerif),
            ("Unchanged", Family::Serif),
            ("Retained", Family::Serif),
            ("Initial", Family::SansSerif)
        ]
    );
}

#[test]
fn alternative_fonts_change_actual_pixels_and_metrics_and_keep_text_selection_aligned() {
    let make = |font: &str| {
        scene(
            &format!("<main style='font-family:{font};font-size:30px'>iiii WWWW 日本語</main>"),
            700,
        )
    };
    let sans = make("sans-serif");
    let serif = make("serif");
    let mono = make("monospace");
    for d in [&sans, &serif, &mono] {
        let w = |t: &str| d.find(t, 4)[0].bounds[0].w;
        let region = d.find("語", 4)[0].bounds[0];
        let at = |x| d.text_position(x, region.y + 10).unwrap();
        let selection = d
            .select_text(at(region.x), at(region.x + region.w))
            .unwrap();
        assert_eq!(selection.text, "語");
        assert_eq!(selection.bounds, [region]);
        if std::ptr::eq(d, &mono) {
            assert_eq!(w("iiii"), w("WWWW"));
        } else {
            assert!(w("iiii") < w("WWWW"));
        }
    }
    let pixels = |d: &Scene| Surface::render(d, 90, 0).png();
    assert_ne!(pixels(&sans), pixels(&serif));
    assert_ne!(pixels(&serif), pixels(&mono));
}
