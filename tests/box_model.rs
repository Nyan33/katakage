use katakage::{
    css::Color,
    dom::Document,
    layout::{layout, Op, Rect},
};
use std::path::Path;
#[test]
fn percent_max_width_centering_and_longhands_are_composed() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    let d=Document::parse("<style>main{width:75%;max-width:400px;box-sizing:border-box;margin:10px auto 20px;padding:8px 20px;background:#a00}main{padding-left:12px;padding-bottom:14px!important}p{margin:0;padding:0;line-height:24px}main{padding:10px 20px 2px 12px}</style><main><p>one</p></main>").unwrap();
    for (viewport, width, x) in [(800, 400, 200), (320, 240, 40)] {
        let sc = layout(&d, viewport, &root, &page);
        let region = sc
            .ops()
            .iter()
            .find_map(|op| {
                if let Op::Rect(r, Color(170, 0, 0)) = op {
                    Some(*r)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(
            region,
            Rect {
                x,
                y: 10,
                w: width,
                h: 48
            }
        );
        assert_eq!(sc.height, 78);
        assert!(sc
            .ops()
            .iter()
            .any(|op| matches!(op,Op::Text{rect,text,..} if text=="one"&&rect.x==x+12)));
    }
}
