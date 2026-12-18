use katakage::{
    css::Color,
    dom::Document,
    layout::{layout, Op, Rect},
};
use std::path::Path;
#[test]
fn the_same_cards_share_a_row_then_wrap_with_links_at_real_positions() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("workbench/cards.html");
    let d=Document::parse("<style>section{display:flex;flex-wrap:wrap;gap:12px}article{flex-basis:150px;flex-grow:1;background:#19191a;padding:8px;box-sizing:border-box}</style><section><article><a href='index.html'>One</a></article><article><a href='typography.html'>Two</a></article><article><a href='cards.html'>Three</a></article></section>").unwrap();
    let card_bounds = |w| {
        let scene = layout(&d, w, &root, &page);
        for (r, href) in &scene.links {
            assert_eq!(scene.hit(r.x, r.y), Some(href.as_str()));
        }
        scene
            .ops()
            .into_iter()
            .filter_map(|op| {
                if let Op::Rect(r, Color(25, 25, 26)) = op {
                    Some(*r)
                } else {
                    None
                }
            })
            .collect::<Vec<Rect>>()
    };
    let wide = card_bounds(620);
    assert_eq!(wide.len(), 3);
    assert_eq!((wide[0].y, wide[1].y, wide[2].y), (0, 0, 0));
    assert_eq!(wide[2].x + wide[2].w, 620);
    assert_eq!(wide[1].x - wide[0].w, 12);
    let narrow = card_bounds(320);
    assert_eq!(narrow[0].y, 0);
    assert_eq!(narrow[1].y, 0);
    assert_eq!(narrow[2].y, narrow[0].h + 12);
    assert_eq!(narrow[2].x, 0);
}
