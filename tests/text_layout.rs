use katakage::{
    dom::Document,
    layout::{layout, Op},
};
use std::path::Path;
#[test]
fn paragraphs_and_preformatted_lines_keep_their_own_axis() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    let d=Document::parse("<style>p,pre{margin:0}main{font-size:20px;line-height:1.75}p{font-size:150%;text-align:right}pre{font-size:1em}</style><main><p>word</p><pre>a  b\n    c</pre></main>").unwrap();
    let s = layout(&d, 200, &root, &page);
    let t: Vec<_> = s
        .ops()
        .iter()
        .filter_map(|op| {
            if let Op::Text {
                text,
                rect,
                baseline,
                style,
            } = op
            {
                Some((text.as_str(), rect, baseline, style.font))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(t[0].0, "word");
    assert_eq!(t[0].3, 30);
    assert_eq!(t[0].1.x + t[0].1.w, 200);
    assert_eq!(t[1].0, "a  b");
    assert_eq!(t[2].0, "    c");
    assert_eq!((*t[1].2, *t[2].2), (73, 108));
    assert_eq!(t[1].1.x, 0);
    assert_eq!(t[2].1.x, 0);
}
