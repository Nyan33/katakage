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

#[test]
fn root_rem_and_relative_line_height_cascade_before_text_reflows() {
    fn sample(style: &str) -> Vec<(String, i32, i32)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let page = root.join("index.html");
        let d = Document::parse(&format!(
            "<style>{style} div,p{{margin:0}}</style><div><p>one<br>two</p></div>"
        ))
        .unwrap();
        layout(&d, 500, &root, &page)
            .ops()
            .iter()
            .filter_map(|op| match op {
                Op::Text {
                    text,
                    style,
                    baseline,
                    ..
                } => Some((text.clone(), style.font, *baseline)),
                _ => None,
            })
            .collect()
    }
    for p in [
        "font-size:1.5rem;line-height:125%",
        "line-height:125%;font-size:1.5rem",
    ] {
        let t = sample(&format!(
            "html{{font-size:20px}}div{{font-size:11px}}p{{{p}}}"
        ));
        assert_eq!(t[0].1, 30);
        assert_eq!(t[1].2 - t[0].2, 38);
    }
    let t = sample("html{font-size:2rem}div{line-height:1.5rem;font-size:12px}p{font-size:25px}");
    assert_eq!(t[1].2 - t[0].2, 54);
    let absolute =
        sample("html{font-size:20px}div{font-size:2rem;line-height:125%}p{font-size:20px}");
    let relative =
        sample("html{font-size:20px}div{font-size:2rem;line-height:1.25}p{font-size:20px}");
    assert_eq!(absolute[1].2 - absolute[0].2, 50);
    assert_eq!(relative[1].2 - relative[0].2, 25);
    let invalid=sample("html{font-size:20px}p{font-size:1.1rem;font-size:-2rem;line-height:2em;line-height:NaNrem}");
    assert_eq!(invalid[0].1, 22);
    assert_eq!(invalid[1].2 - invalid[0].2, 44);
}
