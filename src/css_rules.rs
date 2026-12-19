//! Static CSS rule boundaries and a small viewport-media query subset.
pub(crate) fn media_matches(query: &str, width: i32, height: Option<i32>) -> bool {
    let q = query.trim().to_ascii_lowercase();
    q.split(',')
        .any(|entry| media_branch(entry.trim(), width, height))
}
fn media_branch(mut q: &str, w: i32, h: Option<i32>) -> bool {
    if q.is_empty() {
        return false;
    }
    if q.starts_with("screen") || q.starts_with("all") {
        let n = if q.starts_with("screen") { 6 } else { 3 };
        q = &q[n..];
        if q.is_empty() {
            return true;
        }
        let Some(rest) = and(q) else { return false };
        q = rest;
    }
    loop {
        let Some(expr) = q.strip_prefix('(') else {
            return false;
        };
        let Some((check, rest)) = expr.split_once(')') else {
            return false;
        };
        let Some((property, limit)) = check.split_once(':') else {
            return false;
        };
        if !condition(property.trim(), limit.trim(), w, h) {
            return false;
        }
        if rest.trim().is_empty() {
            return true;
        }
        let Some(remainder) = and(rest) else {
            return false;
        };
        q = remainder;
    }
}
fn condition(key: &str, value: &str, w: i32, h: Option<i32>) -> bool {
    if key == "orientation" {
        return h.filter(|h| *h > 0 && w > 0).is_some_and(|h| match value {
            "portrait" => h >= w,
            "landscape" => w > h,
            _ => false,
        });
    }
    if matches!(
        key,
        "min-aspect-ratio" | "max-aspect-ratio" | "aspect-ratio"
    ) {
        let Some(h) = h.filter(|h| *h > 0 && w > 0) else {
            return false;
        };
        let (num, den) = value.split_once('/').unwrap_or((value, "1"));
        // Accept positive, bounded ratio components only. Compare cross products
        // in f64 so common ratios match exactly at e.g. 1280 by 720.
        let positive = |x: &str| {
            x.trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v > 0. && *v <= 1e9)
        };
        let (Some(n), Some(d)) = (positive(num), positive(den)) else {
            return false;
        };
        let a = f64::from(w) * d;
        let b = f64::from(h) * n;
        return match key {
            "min-aspect-ratio" => a >= b,
            "max-aspect-ratio" => a <= b,
            _ => a == b,
        };
    }
    let Some(bound) = value
        .strip_suffix("px")
        .or_else(|| (value == "0").then_some(value))
        .and_then(|v| v.parse::<f32>().ok())
    else {
        return false;
    };
    if !bound.is_finite() || bound < 0. {
        return false;
    }
    match key {
        "min-width" => w as f32 >= bound,
        "max-width" => w as f32 <= bound,
        "width" => w as f32 == bound,
        "min-height" => h.is_some_and(|v| v as f32 >= bound),
        "max-height" => h.is_some_and(|v| v as f32 <= bound),
        "height" => h.is_some_and(|v| v as f32 == bound),
        _ => false,
    }
}
fn and(rest: &str) -> Option<&str> {
    let r = rest.trim_start().strip_prefix("and")?;
    r.starts_with(char::is_whitespace).then(|| r.trim_start())
}
/// Splits whole top-level rules. Strings/comments are opaque, and unsupported
/// at-rules can be ignored without discarding the rules that follow.
pub(crate) struct Rules<'a>(&'a str);
impl<'a> Rules<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        Self(source)
    }
}
impl<'a> Iterator for Rules<'a> {
    type Item = (&'a str, &'a str);
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            self.0 = self.0.trim_start();
            let (i, c) = boundary(self.0, b";{", false)?;
            let head = self.0[..i].trim();
            self.0 = &self.0[i + 1..];
            if c == b';' {
                continue;
            }
            let (close, _) = boundary(self.0, b"}", true)?;
            let body = &self.0[..close];
            self.0 = &self.0[close + 1..];
            if !head.is_empty() {
                return Some((head, body));
            }
        }
    }
}
/// Leading semicolon statements only; stop at the first CSS block or EOF.
pub(crate) struct LeadingStatements<'a>(pub(crate) &'a str);
impl<'a> Iterator for LeadingStatements<'a> {
    type Item = &'a str;
    fn next(&mut self) -> Option<Self::Item> {
        let s = std::mem::take(&mut self.0).trim_start();
        let (i, end) = boundary(s, b";{", false)?;
        if end != b';' {
            return None;
        }
        self.0 = &s[i + 1..];
        Some(s[..i].trim())
    }
}

pub(crate) struct Parts<'a> {
    rest: Option<&'a str>,
    sep: u8,
}
impl<'a> Parts<'a> {
    pub(crate) fn new(source: &'a str, sep: u8) -> Self {
        Self {
            rest: Some(source),
            sep,
        }
    }
}
impl<'a> Iterator for Parts<'a> {
    type Item = &'a str;
    fn next(&mut self) -> Option<Self::Item> {
        let s = self.rest.take()?;
        if let Some((i, _)) = boundary(s, &[self.sep], false) {
            self.rest = Some(&s[i + 1..]);
            Some(&s[..i])
        } else {
            Some(s)
        }
    }
}
fn boundary(s: &str, delimiters: &[u8], block: bool) -> Option<(usize, u8)> {
    let mut in_quote = None;
    let mut escape = false;
    let mut curled = 0u32;
    let mut paren = 0u32;
    let mut bracket = 0u32;
    for (i, c) in s.bytes().enumerate() {
        if escape {
            escape = false;
            continue;
        }
        if c == b'\\' {
            escape = true;
            continue;
        }
        if let Some(q) = in_quote {
            if c == q {
                in_quote = None
            }
            continue;
        }
        if matches!(c, b'\'' | b'"') {
            in_quote = Some(c);
            continue;
        }
        if c == b'(' {
            paren += 1
        }
        if c == b')' {
            paren = paren.saturating_sub(1)
        }
        if c == b'[' {
            bracket += 1;
        }
        if c == b']' {
            bracket = bracket.saturating_sub(1);
        }
        if paren != 0 || bracket != 0 {
            continue;
        }
        if curled == 0 && delimiters.contains(&c) {
            return Some((i, c));
        }
        if block && c == b'{' {
            curled += 1
        }
        if block && c == b'}' {
            curled = curled.saturating_sub(1)
        }
    }
    None
}
pub(crate) fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    let mut quote = None;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if escaped {
            out.push(c);
            escaped = false;
            continue;
        }
        if c == '\\' {
            out.push(c);
            escaped = true;
            continue;
        }
        if let Some(q) = quote {
            out.push(c);
            if c == q {
                quote = None
            }
            continue;
        }
        if matches!(c, '\'' | '"') {
            out.push(c);
            quote = Some(c);
            continue;
        }
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            while let Some(next) = chars.next() {
                if next == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    break;
                }
            }
            out.push(' ');
        } else {
            out.push(c)
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basic_width_media() {
        assert!(media_matches(
            "screen and (min-width: 500px) and (max-width: 700px)",
            600,
            None
        ));
        assert!(media_matches("print, (max-width: 400px)", 300, None));
        assert!(!media_matches("(width: 200px)", 201, None));
        assert!(!media_matches("screening, (unknown: 200px)", 200, None));
        assert!(!media_matches("not screen", 200, None));
    }

    #[test]
    fn viewport_orientation_and_ratio_are_not_inferred_without_height() {
        assert!(media_matches(
            "screen and (orientation: landscape) and (aspect-ratio: 16/9)",
            1280,
            Some(720)
        ));
        assert!(media_matches(
            "(orientation: portrait) and (min-aspect-ratio: 1)",
            480,
            Some(480)
        ));
        assert!(media_matches(
            "(max-aspect-ratio: 1/2), (min-width: 999px)",
            360,
            Some(800)
        ));
        for condition in [
            "(max-aspect-ratio: 0/0)",
            "(aspect-ratio: 2/0)",
            "(orientation: square)",
            "(aspect-ratio: -1/2)",
            "(aspect-ratio: 1 / 2 / 3)",
        ] {
            assert!(!media_matches(condition, 480, Some(480)));
        }
        assert!(!media_matches(
            "(orientation: portrait), (min-aspect-ratio: 1)",
            480,
            None
        ));
    }
    #[test]
    fn nested_rules_preserve_following_rules() {
        let src=strip_comments("@charset 'utf-8'; @media (max-width: 60px) { p { color: red } } p { unsupported: '/* ; { } */' } /* gone */ a { color: blue }");
        let heads: Vec<_> = Rules::new(&src).map(|(h, _)| h).collect();
        assert_eq!(heads, ["@media (max-width: 60px)", "p", "a"]);
    }
}
