use std::sync::OnceLock;
pub struct Glyph {
    pub w: usize,
    pub h: usize,
    pub left: i32,
    pub top: i32,
    advance: i32,
    pub mask: &'static [u8],
}
fn atlas() -> &'static Vec<Glyph> {
    static FONT: OnceLock<Vec<Glyph>> = OnceLock::new();
    FONT.get_or_init(|| {
        let mut b = include_bytes!("../assets/local-sans.bin").as_slice();
        let mut out = vec![];
        for _ in 32..127 {
            let (w, h) = (b[0] as usize, b[1] as usize);
            out.push(Glyph {
                w,
                h,
                left: b[2] as i32 - 128,
                top: b[3] as i32 - 128,
                advance: u16::from_le_bytes([b[4], b[5]]) as i32,
                mask: &b[6..6 + w * h],
            });
            b = &b[6 + w * h..]
        }
        out
    })
}
pub fn glyph(c: char) -> &'static Glyph {
    let n = if c == '\u{a0}' {
        32
    } else if (' '..='~').contains(&c) {
        c as u32
    } else {
        '?' as u32
    };
    &atlas()[(n - 32) as usize]
}
/// The only generic families in the independent local renderer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Family {
    #[default]
    SansSerif,
    Serif,
    Monospace,
}
impl Family {
    pub(crate) fn bytes(self) -> &'static [u8] {
        match self {
            Self::SansSerif => include_bytes!("../assets/dejavu-sans-2.37.ttf"),
            Self::Serif => include_bytes!("../assets/dejavu-serif-2.37.ttf"),
            Self::Monospace => include_bytes!("../assets/dejavu-mono-2.37.ttf"),
        }
    }
    pub(crate) fn shaped(self, s: &str) -> bool {
        self != Self::SansSerif || s.chars().any(|c| !c.is_ascii() && c != '\u{a0}')
    }
}
pub fn advance(c: char, size: i32) -> i32 {
    Family::SansSerif.advance(c, size)
}
pub fn measure(s: &str, size: i32) -> i32 {
    Family::SansSerif.measure(s, size)
}
impl Family {
    pub(crate) fn advance(self, c: char, size: i32) -> i32 {
        if self != Self::SansSerif || (!c.is_ascii() && c != '\u{a0}') {
            let mut data = [0; 4];
            crate::font_fallback::shape(c.encode_utf8(&mut data), size, self).width
        } else {
            ((glyph(c).advance * size + 1536) / 3072).max(1)
        }
    }
    pub(crate) fn measure(self, s: &str, size: i32) -> i32 {
        if self.shaped(s) {
            crate::font_fallback::shape(s, size, self).width
        } else {
            s.chars().map(|c| advance(c, size)).sum()
        }
    }
}
