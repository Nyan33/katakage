use katakage::{
    css::Color,
    dom::Document,
    layout::{layout, Op},
};
use std::path::Path;
#[test]
fn attribute_values_and_a_quoted_semicolon_do_not_split_a_css_rule() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    let html = r#"<style>p[data-name="NORTH,WEST" i], p[data-choice~='picked'] { ignore: '; background: #bad'; color: #a34 }
main > p:nth-child(even):last-child{background:#abc}
#朝[title]{font-size:30px}
</style><main><p id='朝' title='yes' data-name='north,west'>Morning</p><p data-choice='active picked'>Dusk</p></main>"#;
    let scene = layout(&Document::parse(html).unwrap(), 720, &root, &page);
    let styles = scene
        .ops()
        .iter()
        .filter_map(|op| {
            if let Op::Text { text, style, .. } = op {
                Some((text.as_str(), style.color, style.font))
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    assert_eq!(
        styles,
        [
            ("Morning", Color(170, 51, 68), 30),
            ("Dusk", Color(170, 51, 68), 18)
        ]
    );
    assert!(scene
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Rect(_, Color(170, 187, 204)))));
    assert!(!scene
        .ops()
        .iter()
        .any(|op| matches!(op, Op::Rect(_, Color(187, 170, 221)))));
}
