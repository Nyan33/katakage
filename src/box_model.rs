//! CSS-sized block boxes for the static viewer. Vertical margin collapsing,
//! negative margins and overflow are outside this first layout subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Length {
    Px(i32),
    Percent(i32),
    Em(i32),
}
impl Length {
    pub(crate) const ZERO: Self = Self::Px(0);
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let v = text.trim();
        if v == "0" {
            return Some(Self::ZERO);
        }
        let (s, q) = if let Some(n) = v.strip_suffix("px") {
            (n, 0)
        } else if let Some(n) = v.strip_suffix('%') {
            (n, 1)
        } else if let Some(n) = v.strip_suffix("em") {
            (n, 2)
        } else {
            return None;
        };
        let x = s.trim().parse::<f32>().ok()?;
        if !x.is_finite() || !(0.0..=4096.0).contains(&x) {
            return None;
        }
        let milli = (x * 1000.0).round() as i32;
        Some(match q {
            0 => Self::Px(milli),
            1 => Self::Percent(milli),
            _ => Self::Em(milli),
        })
    }
    pub(crate) fn resolve(self, available: i32, font: i32) -> i32 {
        match self {
            Self::Px(x) => (x + 500) / 1000,
            Self::Percent(x) => ((i64::from(x) * i64::from(available) + 50000) / 100000) as i32,
            Self::Em(x) => ((i64::from(x) * i64::from(font) + 500) / 1000) as i32,
        }
        .clamp(0, 4096)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Margin {
    Auto,
    Length(Length),
}
impl Margin {
    pub(crate) const ZERO: Self = Self::Length(Length::ZERO);
    pub(crate) fn parse(text: &str) -> Option<Self> {
        if text == "auto" {
            Some(Self::Auto)
        } else {
            Length::parse(text).map(Self::Length)
        }
    }
    fn resolve(self, w: i32, font: i32) -> i32 {
        match self {
            Self::Auto => 0,
            Self::Length(l) => l.resolve(w, font),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum Height {
    Local(Length),
    Viewport(i32),
}
impl Height {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        if let Some(v) = text.strip_suffix("vh") {
            let percent = v.parse::<f32>().ok()?;
            if !percent.is_finite() || !(0.0..=4096.0).contains(&percent) {
                return None;
            }
            return Some(Self::Viewport((percent * 1000.).round() as i32));
        }
        Length::parse(text).map(Self::Local)
    }
    fn resolve(self, parent_h: Option<i32>, viewport_h: Option<i32>, font: i32) -> Option<i32> {
        match self {
            Self::Local(x @ Length::Percent(_)) => parent_h.map(|v| x.resolve(v, font)),
            Self::Local(x) => Some(x.resolve(0, font)),
            Self::Viewport(pct) => viewport_h.map(|v| Length::Percent(pct).resolve(v, font)),
        }
    }
}
pub(crate) struct VerticalBox {
    height: Option<i32>,
    min: i32,
    max: i32,
    edges: i32,
}
impl VerticalBox {
    pub(crate) fn definite_content_height(&self) -> Option<i32> {
        self.height.map(|v| self.clamp_outer(v) - self.edges)
    }
    fn clamp_outer(&self, outer: i32) -> i32 {
        outer.min(self.max).max(self.min).max(self.edges)
    }
    pub(crate) fn outer_height(&self, natural_outer: i32) -> i32 {
        self.clamp_outer(self.height.unwrap_or(natural_outer))
    }
}
#[derive(Clone, Debug)]
pub(crate) struct BoxModel {
    pub(crate) width: Option<Length>,
    pub(crate) max: Option<Length>,
    pub(crate) min: Option<Length>,
    pub(crate) height: Option<Height>,
    pub(crate) min_height: Option<Height>,
    pub(crate) max_height: Option<Height>,
    pub(crate) padding: [Length; 4],
    pub(crate) margin: [Margin; 4],
    pub(crate) border_box: bool,
    pub(crate) stroke_enabled: bool,
    pub(crate) stroke_width: Length,
}
impl Default for BoxModel {
    fn default() -> Self {
        Self {
            width: None,
            max: None,
            min: None,
            height: None,
            min_height: None,
            max_height: None,
            padding: [Length::ZERO; 4],
            margin: [Margin::ZERO; 4],
            border_box: false,
            stroke_enabled: false,
            stroke_width: Length::Px(3000),
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct UsedBox {
    pub(crate) outer_w: i32,
    pub(crate) margin_l: i32,
    pub(crate) margin_t: i32,
    pub(crate) margin_b: i32,
    pub(crate) pad: [i32; 4],
    pub(crate) stroke: i32,
}
impl BoxModel {
    pub(crate) fn vertical(
        &self,
        containing: Option<i32>,
        viewport: Option<i32>,
        font: i32,
        edges: i32,
    ) -> VerticalBox {
        let inset = if self.border_box { 0 } else { edges };
        let resolve = |h: Option<Height>| {
            h.and_then(|m| m.resolve(containing, viewport, font))
                .map(|v| v + inset)
        };
        VerticalBox {
            height: resolve(self.height),
            min: resolve(self.min_height).unwrap_or(0),
            max: resolve(self.max_height).unwrap_or(i32::MAX),
            edges,
        }
    }
    pub(crate) fn block(&self, w: i32, font: i32) -> UsedBox {
        let mut m = self.margin.map(|l| l.resolve(w, font));
        m[3] = m[3].min(w.saturating_sub(1));
        m[1] = m[1].min(w.saturating_sub(1 + m[3]));
        let available = (w - m[1] - m[3]).max(1);
        let stroke = if self.stroke_enabled {
            self.stroke_width.resolve(w, font)
        } else {
            0
        };
        let mut p = self.padding.map(|l| l.resolve(w, font) + stroke);
        let extra = if self.border_box { 0 } else { p[3] + p[1] };
        let target = |l: Length| l.resolve(w, font) + extra;
        let outer = self
            .width
            .map_or(available, target)
            .min(self.max.map_or(i32::MAX, target))
            .max(self.min.map_or(0, target))
            .clamp(1, available);
        let balance = (available - outer).max(0);
        if self.margin[3] == Margin::Auto {
            m[3] += if self.margin[1] == Margin::Auto {
                balance / 2
            } else {
                balance
            };
        }
        p[3] = p[3].min(outer - 1);
        p[1] = p[1].min(outer - 1 - p[3]);
        UsedBox {
            outer_w: outer,
            margin_l: m[3],
            margin_t: m[0],
            margin_b: m[2],
            pad: p,
            stroke,
        }
    }
    pub(crate) fn image_width(&self, available: i32, font: i32, hint: i32) -> i32 {
        let mut w = self.width.map_or(hint, |x| x.resolve(available, font));
        if let Some(max) = self.max {
            w = w.min(max.resolve(available, font));
        }
        if let Some(min) = self.min {
            w = w.max(min.resolve(available, font));
        }
        w.clamp(1, 2048)
    }
}
pub(crate) fn shorthand<'a>(
    value: &'a str,
    keys: [&'static str; 4],
    valid: impl Fn(&str) -> bool,
) -> Option<[(&'static str, &'a str); 4]> {
    let v = value.split_ascii_whitespace().collect::<Vec<_>>();
    if v.is_empty() || v.len() > 4 || !v.iter().all(|s| valid(s)) {
        return None;
    }
    let t = v[0];
    let r = *v.get(1).unwrap_or(&t);
    let b = *v.get(2).unwrap_or(&t);
    let l = *v.get(3).unwrap_or(&r);
    Some([(keys[0], t), (keys[1], r), (keys[2], b), (keys[3], l)])
}
