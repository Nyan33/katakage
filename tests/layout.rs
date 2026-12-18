use katakage::{
    dom::Document,
    layout::{layout, Op},
    resource,
};
use std::path::PathBuf;
fn file() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/index.html")
        .canonicalize()
        .unwrap()
}
#[test]
fn reflow_and_link() {
    let p = file();
    let d = Document::parse(&resource::text(&p, 2_000_000).unwrap()).unwrap();
    let at = |w| layout(&d, w, p.parent().unwrap(), &p);
    let wide = at(900);
    let narrow = at(320);
    assert!(wide.warnings.is_empty());
    assert!(narrow.warnings.is_empty());
    let lines = |sc: &katakage::layout::Scene| {
        sc.ops()
            .iter()
            .filter_map(|op| {
                if let Op::Text { baseline, .. } = op {
                    Some(*baseline)
                } else {
                    None
                }
            })
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    assert!(lines(&narrow) > lines(&wide));
    for s in [&wide, &narrow] {
        let (r, h) = s.links.first().unwrap();
        assert_eq!(s.hit(r.x + 1, r.y + 1), Some(h.as_str()));
        assert_eq!(h, "study.html");
        assert!(s.hit(0, 0).is_none());
        assert!(s
            .ops()
            .iter()
            .any(|op| matches!(op,Op::Image(_,im) if im.width==160)));
        for op in s.ops() {
            if let Op::Text { rect, .. } = op {
                assert!(rect.x >= 0 && rect.x + rect.w <= s.width, "{rect:?}")
            }
        }
    }
}
#[test]
fn local_navigation_only() {
    let p = file();
    let root = p.parent().unwrap();
    let target = resource::local(root, &p, "study.html").unwrap();
    assert_eq!(target.file_name().unwrap(), "study.html");
    assert!(resource::local(root, &p, "https://example.com").is_err());
    assert!(resource::local(root, &p, "../Cargo.toml").is_err());
}
#[test]
fn inline_text_not_auto_spaced() {
    let p = file();
    let d = Document::parse("<p>mid<span>dle</span> word</p>").unwrap();
    let s = layout(&d, 500, p.parent().unwrap(), &p);
    let rects: Vec<_> = s
        .ops()
        .iter()
        .filter_map(|op| {
            if let Op::Text { rect, .. } = op {
                Some(rect)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(rects[0].x + rects[0].w, rects[1].x);
    assert!(rects[1].x + rects[1].w < rects[2].x);
}
