use katakage::{dom::Document, layout};
use std::path::Path;

#[test]
fn japanese_wrap_fills_the_first_line_and_does_not_orphan_closing_punctuation() {
    use layout::Op;
    let input = "Start 日本語、日本語。片陰とひらがな。カタカナ、日本語。";
    let doc = Document::parse(&format!("<main style='font-size:20px'>{input}</main>")).unwrap();
    let scene = layout::layout_viewport(&doc, 148, 190, Path::new("."), Path::new("index.html"));
    let mut lines: Vec<(i32, String)> = vec![];
    for op in scene.ops() {
        if let Op::Text {
            baseline,
            text,
            rect,
            ..
        } = op
        {
            assert!(rect.x + rect.w <= 148);
            if lines.last().map(|(y, _)| y) != Some(baseline) {
                lines.push((*baseline, String::new()));
            }
            lines.last_mut().unwrap().1.push_str(text);
        }
    }
    assert!(lines.len() > 2);
    assert!(lines[0].1.starts_with("Start日本語"));
    assert!(lines
        .iter()
        .all(|(_, v)| !v.starts_with(['、', '。', '）', '！'])));
    let selection = scene
        .select_text(
            scene.text_position(-100, -100).unwrap(),
            scene.text_position(2000, scene.height + 5).unwrap(),
        )
        .unwrap();
    assert_eq!(selection.text, input);
    let before = lines[0].1.chars().rev().take(3).collect::<Vec<_>>();
    let across = before
        .into_iter()
        .rev()
        .chain(lines[1].1.chars().take(3))
        .collect::<String>();
    assert!(input.contains(&across));
    let matches = scene.find(&across, 10);
    assert!(
        matches
            .iter()
            .any(|m| m.bounds.windows(2).any(|p| p[0].y != p[1].y)),
        "find highlights did not span the actual wrap: {across} / {lines:?}"
    );
}
