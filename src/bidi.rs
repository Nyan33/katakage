//! Layout-order metadata; unlike the shaper, this module never draws glyphs.
use unicode_bidi::{Level, ParagraphBidiInfo};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Direction {
    #[default]
    Ltr,
    Rtl,
    Auto,
}
fn level(d: Direction) -> Option<Level> {
    match d {
        Direction::Ltr => Some(Level::ltr()),
        Direction::Rtl => Some(Level::rtl()),
        Direction::Auto => None,
    }
}
pub(crate) fn visual_order(
    text: &str,
    items: &[usize],
    direction: Direction,
) -> (bool, Vec<usize>) {
    let p = ParagraphBidiInfo::new(text, level(direction));
    let levels = p.reordered_levels(0..text.len());
    let groups = items
        .iter()
        .map(|&offset| levels.get(offset).copied().unwrap_or(p.paragraph_level))
        .collect::<Vec<_>>();
    (
        p.paragraph_level.is_rtl(),
        ParagraphBidiInfo::reorder_visual(&groups),
    )
}
