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

#[test]
fn weight_selects_actual_font_files_not_a_stroked_simulation() {
    let source = r#"<style>.proof {font-weight: 400}
      .strong {font-weight:bolder}.override {font-weight:bolder; font-weight:1800}
      .quiet {font-weight:lighter}.initial {font-weight:initial}</style>
      <main class="proof"><p>Base</p><p class="strong">Bold <a class="quiet">Quiet</a></p>
      <p class="override">Inherited</p><p class="initial">Standard</p></main>"#;
    let weights = scene(source, 640)
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { text, style, .. } => Some((text.clone(), style.font_weight)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        weights,
        [
            ("Base".into(), 400),
            ("Bold".into(), 700),
            ("Quiet".into(), 400),
            ("Inherited".into(), 700),
            ("Standard".into(), 400),
        ]
    );
    for family in ["sans-serif", "serif", "monospace"] {
        let w = |weight| {
            let fixture = format!(
                "<body style='font-family:{family};font-weight:{weight};font-size:34px'>Katakage</body>"
            );
            let d = scene(&fixture, 650);
            let surface = Surface::render_at_scale(&d, 70, 0, 1.5);
            let density = surface.bytes.chunks_exact(3).filter(|p| p[0] < 128).count();
            (density, surface.bytes)
        };
        let (normal, plain) = w("normal");
        let (bold, heavy) = w("bold");
        assert!(normal > 80 && bold > normal, "{family}: {normal} {bold}");
        assert_ne!(plain, heavy, "{family}");
        assert_eq!(w("600").1, heavy);
        assert_eq!(w("500").1, plain);
    }
}

#[test]
fn semantic_inline_faces_have_real_defaults_but_do_not_override_author_css() {
    let d=scene("<main><strong>Strong</strong> <b style='font-weight:normal'>Quiet</b> <kbd>Ctrl</kbd> <code style='font-family:serif'>Term</code> <samp>Example</samp><h4>Section</h4>End</main>",640);
    let emitted = d
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text {
                text, style, rect, ..
            } => Some((text.as_str(), style.font_weight, style.font_family, rect.y)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(emitted.len(), 7);
    assert_eq!((emitted[0].0, emitted[0].1), ("Strong", 700));
    assert_eq!((emitted[1].0, emitted[1].1), ("Quiet", 400));
    assert_eq!(emitted[2].2, Family::Monospace);
    assert_eq!(emitted[3].2, Family::Serif);
    assert_eq!(emitted[4].2, Family::Monospace);
    assert!(emitted[4].3 < emitted[5].3 && emitted[5].3 < emitted[6].3);
}
