//! Read only the explicit, leading import statements supported by this
//! static renderer. The caller must separately grant or deny every URL.
use crate::css_rules::{strip_comments, LeadingStatements};

pub const MAX_STYLE_IMPORTS: usize = 8;
const MAX_REFERENCE: usize = 2048;

#[derive(Debug, PartialEq, Eq)]
pub struct StyleImport {
    pub reference: String,
    pub media: Option<String>,
}

fn quoted(s: &str) -> Option<(&str, &str)> {
    let q = s.as_bytes().first().copied()?;
    if q != b'\'' && q != b'"' {
        return None;
    }
    let rest = &s[1..];
    let end = rest.find(q as char)?;
    let inside = &rest[..end];
    if inside.contains('\\') || inside.is_empty() || inside.chars().any(char::is_control) {
        return None;
    }
    Some((inside, &rest[end + 1..]))
}

fn import_value(value: &str) -> Option<StyleImport> {
    let value = value.trim_start();
    let (path, tail) = if let Some((p, tail)) = quoted(value) {
        (p, tail)
    } else {
        let open = value.get(..4)?;
        if !open.eq_ignore_ascii_case("url(") {
            return None;
        }
        let inner = value[4..].trim_start();
        if let Some((path, rem)) = quoted(inner) {
            (path, rem.trim_start().strip_prefix(')')?)
        } else {
            let (path, rem) = inner.split_once(')')?;
            let path = path.trim();
            if path.is_empty()
                || path.chars().any(|c| {
                    c.is_whitespace() || c.is_control() || matches!(c, '\\' | '\'' | '"' | '(')
                })
            {
                return None;
            }
            (path, rem)
        }
    };
    if path.len() > MAX_REFERENCE {
        return None;
    }
    let media = tail.trim();
    if !media.is_empty() {
        let lower = media.to_ascii_lowercase();
        let is_short_media = media.len() <= 256
            && !lower.contains("supports(")
            && !lower.contains("layer(")
            && media.bytes().all(|b| {
                b.is_ascii_alphanumeric()
                    || matches!(
                        b,
                        b' ' | b'\t' | b'-' | b'_' | b':' | b',' | b'.' | b'/' | b'(' | b')'
                    )
            })
            && (lower.starts_with('(')
                || lower == "all"
                || lower == "screen"
                || lower.starts_with("all ")
                || lower.starts_with("screen "));
        if !is_short_media {
            return None;
        }
    }
    Some(StyleImport {
        reference: path.into(),
        media: (!media.is_empty()).then(|| media.into()),
    })
}

pub fn leading_stylesheet_imports(source: &str) -> Vec<StyleImport> {
    let clean = strip_comments(source);
    let mut imports = vec![];
    for (i, statement) in LeadingStatements(&clean).enumerate() {
        if i >= MAX_STYLE_IMPORTS + 1 || imports.len() >= MAX_STYLE_IMPORTS {
            break;
        }
        let keyword = statement
            .split(|c: char| c.is_ascii_whitespace())
            .next()
            .unwrap_or("");
        if i == 0 && keyword.eq_ignore_ascii_case("@charset") {
            continue;
        }
        if !keyword.eq_ignore_ascii_case("@import") {
            break;
        }
        if let Some(import) = import_value(&statement[keyword.len()..]) {
            imports.push(import);
        }
    }
    imports
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bounded_leading_sheets_are_discovered_without_authority() {
        let source = r#"@charset "UTF-8"; /* non-import: @import 'ignore.css'; */
          @IMPORT url(../palette.css) screen and (min-width:500px);
          @import "words;colors.css";
          @import url('outside.css') layer(other);
          @import "quoted.css" supports(display:grid);
          article {color:red;}
          @import url(unreachable.css);"#;
        assert_eq!(
            leading_stylesheet_imports(source),
            [
                StyleImport {
                    reference: "../palette.css".into(),
                    media: Some("screen and (min-width:500px)".into())
                },
                StyleImport {
                    reference: "words;colors.css".into(),
                    media: None
                },
            ]
        );
        assert!(leading_stylesheet_imports("@import 'no-semicolon.css'").is_empty());
        assert!(leading_stylesheet_imports("@media all { @import 'nested.css'; }").is_empty());
        let many = "@import 'same.css';".repeat(40);
        assert_eq!(leading_stylesheet_imports(&many).len(), MAX_STYLE_IMPORTS);
    }
}
