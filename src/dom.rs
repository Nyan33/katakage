use std::collections::BTreeMap;

pub type Id = usize;
#[derive(Debug, Clone)]
pub enum Kind {
    Element {
        tag: String,
        attrs: BTreeMap<String, String>,
    },
    Text(String),
}
#[derive(Debug)]
pub struct Node {
    pub kind: Kind,
    pub children: Vec<Id>,
}
impl Node {
    pub fn tag(&self) -> &str {
        match &self.kind {
            Kind::Element { tag, .. } => tag,
            _ => "",
        }
    }
    pub fn attr(&self, k: &str) -> Option<&str> {
        match &self.kind {
            Kind::Element { attrs, .. } => attrs.get(k).map(String::as_str),
            _ => None,
        }
    }
}
#[derive(Debug)]
pub struct Document {
    pub nodes: Vec<Node>,
}
fn name(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b':' | b'_')
}
fn entities(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let val = rest.find(';').filter(|&j| j <= 12).and_then(|j| {
            let e = &rest[..j];
            let ch = match e {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                _ => {
                    let n = if let Some(h) = e.strip_prefix("#x") {
                        u32::from_str_radix(h, 16).ok()
                    } else {
                        e.strip_prefix('#')?.parse().ok()
                    };
                    char::from_u32(n?)?
                }
            };
            Some((ch, j + 1))
        });
        if let Some((c, n)) = val {
            out.push(c);
            rest = &rest[n..]
        } else {
            out.push('&')
        }
    }
    out.push_str(rest);
    out
}
impl Document {
    pub fn parse(html: &str) -> Result<Self, String> {
        if html.len() > 2_000_000 {
            return Err("Fixture exceeds 2 MB".into());
        }
        let mut d = Self {
            nodes: vec![Node {
                kind: Kind::Element {
                    tag: "#document".into(),
                    attrs: BTreeMap::new(),
                },
                children: vec![],
            }],
        };
        let mut parents = vec![0usize];
        let mut i = 0;
        let b = html.as_bytes();
        while i < b.len() {
            let parent = *parents.last().unwrap();
            let kind = if b[i] != b'<'
                || !b
                    .get(i + 1)
                    .is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'/' | b'!' | b'?'))
            {
                let end = b[i + 1..]
                    .iter()
                    .position(|&c| c == b'<')
                    .map_or(b.len(), |j| i + j + 1);
                let text = entities(&html[i..end]);
                i = end;
                Kind::Text(text)
            } else if html[i..].starts_with("<!--") {
                i = html[i + 4..].find("-->").map_or(b.len(), |j| i + 4 + j + 3);
                continue;
            } else if matches!(b[i + 1], b'!' | b'?') {
                i = html[i..].find('>').map_or(b.len(), |j| i + j + 1);
                continue;
            } else {
                let close = b[i + 1] == b'/';
                i += if close { 2 } else { 1 };
                let n = i;
                while i < b.len() && name(b[i]) {
                    i += 1
                }
                let tag = html[n..i].to_ascii_lowercase();
                let mut attrs = BTreeMap::new();
                let mut self_close = false;
                while i < b.len() {
                    while i < b.len() && b[i].is_ascii_whitespace() {
                        i += 1
                    }
                    if i >= b.len() {
                        break;
                    }
                    if b[i] == b'>' {
                        i += 1;
                        break;
                    }
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'>') {
                        i += 2;
                        self_close = true;
                        break;
                    }
                    let a = i;
                    while i < b.len() && name(b[i]) {
                        i += 1
                    }
                    if a == i {
                        i += 1;
                        continue;
                    }
                    let key = html[a..i].to_ascii_lowercase();
                    let mut value = String::new();
                    while i < b.len() && b[i].is_ascii_whitespace() {
                        i += 1
                    }
                    if b.get(i) == Some(&b'=') {
                        i += 1;
                        while i < b.len() && b[i].is_ascii_whitespace() {
                            i += 1
                        }
                        if let Some(&q) = b.get(i).filter(|q| matches!(q, b'\'' | b'"')) {
                            i += 1;
                            let start = i;
                            while i < b.len() && b[i] != q {
                                i += 1
                            }
                            value = entities(&html[start..i]);
                            if i < b.len() {
                                i += 1
                            }
                        } else {
                            let start = i;
                            while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                                i += 1
                            }
                            value = entities(&html[start..i])
                        }
                    }
                    attrs.entry(key).or_insert(value);
                }
                if close {
                    if let Some(p) = parents.iter().rposition(|&id| d.nodes[id].tag() == tag) {
                        if p > 0 {
                            parents.truncate(p)
                        }
                    }
                    continue;
                }
                let void = matches!(
                    tag.as_str(),
                    "area"
                        | "base"
                        | "br"
                        | "img"
                        | "meta"
                        | "link"
                        | "input"
                        | "hr"
                        | "source"
                        | "wbr"
                        | "track"
                        | "col"
                        | "embed"
                        | "param"
                );
                if !void && !self_close {
                    if parents.len() >= 160 {
                        return Err("Fixture nesting exceeds 160".into());
                    }
                    parents.push(d.nodes.len())
                }
                Kind::Element { tag, attrs }
            };
            let id = d.nodes.len();
            if id >= 50_000 {
                return Err("Fixture exceeds node budget".into());
            }
            d.nodes.push(Node {
                kind,
                children: vec![],
            });
            d.nodes[parent].children.push(id)
        }
        Ok(d)
    }
    pub fn text(&self, id: Id) -> String {
        match &self.nodes[id].kind {
            Kind::Text(s) => s.clone(),
            _ => self.nodes[id]
                .children
                .iter()
                .map(|&i| self.text(i))
                .collect(),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_utf8() {
        let d = Document::parse("<p title='a > b'>Été &amp; air <b>♥</b></p>尾").unwrap();
        assert_eq!(d.text(0), "Été & air ♥尾");
        assert_eq!(d.nodes[1].attr("title"), Some("a > b"));
        assert_eq!(d.nodes[0].children.len(), 2);
    }
    #[test]
    fn void_and_comments() {
        let d = Document::parse("<!-- x -->a<br>b<img src=x>c").unwrap();
        assert_eq!(d.text(0), "abc");
        assert_eq!(d.nodes[0].children.len(), 5);
    }
    #[test]
    fn literal_less() {
        let d = Document::parse("3 < 4 and &#65;").unwrap();
        assert_eq!(d.text(0), "3 < 4 and A");
    }
}
