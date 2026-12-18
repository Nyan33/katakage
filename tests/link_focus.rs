use katakage::{dom::Document, layout};
use std::path::Path;
#[test]
fn broken_lines_and_identical_targets_do_not_change_the_number_of_tab_stops() {
    let source = "<main><p><a href='next.html'>A rather long first link</a> <a href='next.html'>Distinct</a>      <a style='display:none' href='hidden.html'>Hidden</a></p><p><a href='#here'>Fragment</a></p></main>";
    let doc = Document::parse(source).unwrap();
    let at = Path::new("index.html");
    let wide = layout::layout(&doc, 640, Path::new("."), at);
    let narrow = layout::layout(&doc, 80, Path::new("."), at);
    for scene in [&wide, &narrow] {
        let stops = scene.keyboard_links();
        assert_eq!(
            stops.iter().map(|s| s.href.as_str()).collect::<Vec<_>>(),
            ["next.html", "next.html", "#here"]
        );
        assert_ne!(stops[0].id, stops[1].id);
        assert!(stops.iter().all(|s| !s.rects.is_empty()));
        for target in stops {
            let p = target.rects[0];
            assert_eq!(
                scene.hit(p.x + p.w / 2, p.y + p.h / 2),
                Some(target.href.as_str())
            );
        }
    }
    let first = &narrow.keyboard_links()[0];
    assert_eq!(wide.keyboard_links()[0].id, first.id);
    assert!(first.rects.last().unwrap().y > first.rects[0].y);
}
