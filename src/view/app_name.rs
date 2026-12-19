//! An editable suggestion for local registration. Reading this metadata never
//! opens another file, follows a manifest/link or grants a new capability.
use crate::dom::Document;
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn from_head(doc: &Document) -> Option<String> {
    let html = doc
        .nodes
        .first()?
        .children
        .iter()
        .copied()
        .find(|&n| doc.nodes[n].tag() == "html")?;
    let head = doc.nodes[html]
        .children
        .iter()
        .copied()
        .find(|&n| doc.nodes[n].tag() == "head")?;
    doc.nodes[head].children.iter().find_map(|&id| {
        let n = &doc.nodes[id];
        (n.tag() == "meta"
            && n.attr("name")?
                .trim()
                .eq_ignore_ascii_case("application-name"))
        .then(|| label(n.attr("content")?))
        .flatten()
    })
}
fn label(source: &str) -> Option<String> {
    if source.len()>4096 || source.chars().any(|c| {
        (c.is_control() && !c.is_whitespace()) ||
        matches!(c,'\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    }) { return None; }
    // Preserve composed names and non-Latin scripts. Limit bytes as well as
    // graphemes so a single excessively long combining sequence cannot fill UI.
    let mut name = String::new();
    let mut units = 0;
    for word in source.split_whitespace() {
        if !name.is_empty() {
            if units + 1 >= 40 || name.len() + 1 >= 240 {
                break;
            }
            name.push(' ');
            units += 1;
        }
        let mut cut = false;
        for g in word.graphemes(true) {
            if units >= 40 || name.len() + g.len() > 240 {
                cut = true;
                break;
            }
            name.push_str(g);
            units += 1;
        }
        if cut {
            break;
        }
    }
    let trimmed = name.trim_end();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_direction_overrides_and_bounds_whole_graphemes() {
        assert_eq!(label("  Rain\n  図書館  ").as_deref(), Some("Rain 図書館"));
        assert!(label("name\u{202e}txt").is_none());
        let mark = "e\u{0301}";
        assert_eq!(label(&mark.repeat(41)).unwrap(), mark.repeat(40));
        assert!(label(&format!("a{}", "\u{0301}".repeat(220))).is_none());
    }
}
