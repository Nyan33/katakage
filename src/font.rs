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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Typeface {
    pub(crate) family: Family,
    pub(crate) bold: bool,
}
impl Typeface {
    pub(crate) const DEFAULT: Self = Self::new(Family::SansSerif, false);
    pub(crate) const ALL: [Self; 6] = [
        Self::DEFAULT,
        Self::new(Family::SansSerif, true),
        Self::new(Family::Serif, false),
        Self::new(Family::Serif, true),
        Self::new(Family::Monospace, false),
        Self::new(Family::Monospace, true),
    ];
    const fn new(family: Family, bold: bool) -> Self {
        Self { family, bold }
    }
    pub(crate) fn index(self) -> usize {
        self.family as usize * 2 + self.bold as usize
    }
    pub(crate) fn bytes(self) -> &'static [u8] {
        match (self.family, self.bold) {
            (Family::SansSerif, false) => include_bytes!("../assets/dejavu-sans-2.37.ttf"),
            (Family::SansSerif, true) => include_bytes!("../assets/dejavu-sans-bold-2.37.ttf"),
            (Family::Serif, false) => include_bytes!("../assets/dejavu-serif-2.37.ttf"),
            (Family::Serif, true) => include_bytes!("../assets/dejavu-serif-bold-2.37.ttf"),
            (Family::Monospace, false) => include_bytes!("../assets/dejavu-mono-2.37.ttf"),
            (Family::Monospace, true) => include_bytes!("../assets/dejavu-mono-bold-2.37.ttf"),
        }
    }
    pub(crate) fn shaped(self, s: &str) -> bool {
        self != Self::DEFAULT || s.chars().any(|c| !c.is_ascii() && c != '\u{a0}')
    }
    pub(crate) fn advance(self, c: char, size: i32) -> i32 {
        if self != Self::DEFAULT || (!c.is_ascii() && c != '\u{a0}') {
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
pub fn advance(c: char, size: i32) -> i32 {
    Typeface::DEFAULT.advance(c, size)
}
pub fn measure(s: &str, size: i32) -> i32 {
    Typeface::DEFAULT.measure(s, size)
}
