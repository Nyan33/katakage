use katakage::{dom::Document, layout};
use std::path::Path;
fn book(markup: &str) -> layout::Scene {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
    let page = root.join("index.html");
    layout::layout_viewport(&Document::parse(markup).unwrap(), 560, 440, &root, &page)
}
#[test]
fn outline_uses_visible_heading_text_real_geometry_and_local_fragment() {
    let sc=book("<h1 id='intro'>No<em>Space</em><span aria-hidden='true'> Ignore this</span> Here</h1>      <h2 style='display:none'>Not on the page</h2>      <div role='heading' aria-level='3' aria-label='Read under glass'>Visual display</div>      <details><summary>Closed</summary><h2>Hidden in the fold</h2></details>      <h2 role='presentation'>Visual only</h2>");
    let o = sc.outline();
    assert_eq!(o.len(), 2);
    assert_eq!(
        (o[0].level, o[0].name.as_str(), o[0].fragment.as_deref()),
        (1, "NoSpace Here", Some("intro"))
    );
    assert_eq!((o[1].level, o[1].name.as_str()), (3, "Read under glass"));
    assert!(o[0].bounds.h > 0 && o[0].bounds.y < o[1].bounds.y);
    assert!(sc.anchor("intro").is_some());
}
#[test]
fn link_names_separate_same_href_and_keep_image_alt_in_the_reading_order() {
    let sc=book("<a href='study.html'>Before <img src='lightwell.ppm' width='24' alt='Arcade thumbnail'> After</a>      <a href='study.html' aria-label='Override name'>Other label</a>      <a href='study.html' aria-hidden='true'>Not spoken</a>      <a href='study.html'><img src='lightwell.ppm' width='24' alt=''></a>");
    assert_eq!(
        sc.ops()
            .iter()
            .filter(|op| matches!(op, layout::Op::Image(..)))
            .count(),
        2,
        "both ordinary-root references must decode actual images"
    );
    let labels: Vec<_> = sc
        .keyboard_links()
        .iter()
        .map(|n| n.accessible_name.as_deref())
        .collect();
    assert_eq!(
        labels,
        vec![
            Some("Before Arcade thumbnail After"),
            Some("Override name"),
            None,
            None
        ]
    );
}

#[test]
fn same_document_labelledby_names_links_headings_and_choices_without_recursive_chains() {
    let sc = book(
        r#"<aside>
        <span id="one" style="display:none" aria-hidden="true">Japanese <span aria-hidden="true">library</span></span>
        <span id="many" aria-labelledby="many"><span aria-hidden="true">not named</span><em>choices</em>
          <script>not a name</script></span>
        <span id="word">Reserve</span>
      </aside>
      <h1 aria-labelledby="one" aria-label="Not chosen">Visible heading</h1>
      <a href="study.html" aria-labelledby="word missing one word" aria-label="Ignored fallback">Open</a>
      <a href="study.html" aria-labelledby="missing" aria-label="Valid fallback">Second</a>
      <input type="checkbox" aria-labelledby="many">"#,
    );
    assert_eq!(sc.outline()[0].name, "Japanese library");
    assert_eq!(
        sc.keyboard_links()
            .iter()
            .map(|link| link.accessible_name.as_deref())
            .collect::<Vec<_>>(),
        [Some("Reserve Japanese library"), Some("Valid fallback")],
    );
    assert_eq!(sc.choices()[0].label.as_deref(), Some("choices"));
    assert!(sc.find("Japanese library", 4).is_empty());
}

#[test]
fn disabled_choices_keep_reading_order_without_becoming_keyboard_actions() {
    let sc = book("<details><summary>Read more</summary><p>Closed</p></details><input type='checkbox' disabled aria-label='Not available'><a href='study.html'>Next</a><input type='radio' aria-label='Available'>");
    let controls = sc.choices();
    let keys = sc.keyboard_items();
    assert_eq!(keys.len(), 3);
    assert_eq!(sc.disclosures()[0].node_id(), keys[0].id);
    assert!(controls[0].disabled);
    assert!(keys[0].id < controls[0].node_id() && controls[0].node_id() < keys[1].id);
    assert_eq!(controls[1].node_id(), keys[2].id);
    assert!(keys.iter().all(|item| item.id != controls[0].node_id()));
}
