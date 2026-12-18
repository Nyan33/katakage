//! Solid sRGB colors: a bounded subset of CSS Color 4.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Color(pub u8, pub u8, pub u8);
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgba {
    pub color: Color,
    pub alpha: u8,
}
impl Color {
    pub fn parse(text: &str) -> Option<Self> {
        Rgba::parse(text)
            .filter(|c| c.alpha == 255)
            .map(|p| p.color)
    }
}
impl Rgba {
    pub fn parse(text: &str) -> Option<Self> {
        let v = text.trim().to_ascii_lowercase();
        let k = match v.as_str() {
            "transparent" => {
                return Some(Self {
                    color: Color(0, 0, 0),
                    alpha: 0,
                })
            }
            "black" => 0x000000,
            "white" => 0xffffff,
            "red" => 0xff0000,
            "blue" => 0x0000ff,
            "green" => 0x008000,
            "lime" => 0x00ff00,
            "gray" | "grey" => 0x808080,
            "yellow" => 0xffff00,
            "purple" => 0x800080,
            "fuchsia" | "magenta" => 0xff00ff,
            "cyan" | "aqua" => 0x00ffff,
            "rebeccapurple" => 0x663399,
            "silver" => 0xc0c0c0,
            "maroon" => 0x800000,
            "olive" => 0x808000,
            "navy" => 0x000080,
            "teal" => 0x008080,
            x if x.starts_with('#') => return hex(&x[1..]),
            _ => return functional(&v),
        };
        Some(Self {
            color: Color((k >> 16) as u8, (k >> 8) as u8, k as u8),
            alpha: 255,
        })
    }
}
fn hex(v: &str) -> Option<Rgba> {
    if !v.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(v, 16).ok()?;
    let a = |k: u32| (k & 0xff) as u8;
    let d = |k: u32| ((k & 0xf) * 17) as u8;
    let (c, o) = match v.len() {
        3 => (Color(d(n >> 8), d(n >> 4), d(n)), 255),
        4 => (Color(d(n >> 12), d(n >> 8), d(n >> 4)), d(n)),
        6 => (Color(a(n >> 16), a(n >> 8), a(n)), 255),
        8 => (Color(a(n >> 24), a(n >> 16), a(n >> 8)), a(n)),
        _ => return None,
    };
    Some(Rgba { color: c, alpha: o })
}
fn finite(s: &str) -> Option<f64> {
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}
fn ratio(s: &str) -> Option<f64> {
    finite(s.strip_suffix('%')?).map(|v| v / 100.)
}
fn unit(s: &str) -> Option<f64> {
    if s.ends_with('%') {
        ratio(s)
    } else {
        finite(s)
    }
}
fn byte(v: f64) -> u8 {
    (v.clamp(0., 1.) * 255.).round() as u8
}
fn component(s: &str) -> Option<u8> {
    if s.ends_with('%') {
        ratio(s).map(byte)
    } else {
        finite(s).map(|v| byte(v / 255.))
    }
}
fn hue(s: &str) -> Option<f64> {
    let turns = if let Some(a) = s.strip_suffix("turn") {
        finite(a)?
    } else if let Some(a) = s.strip_suffix("grad") {
        finite(a)? / 400.
    } else if let Some(a) = s.strip_suffix("rad") {
        finite(a)? / std::f64::consts::TAU
    } else if let Some(a) = s.strip_suffix("deg") {
        finite(a)? / 360.
    } else {
        finite(s)? / 360.
    };
    Some(turns.rem_euclid(1.0) * 6.)
}
fn hsl(h: &str, s: &str, l: &str) -> Option<Color> {
    let h = hue(h)?;
    let sat = ratio(s)?.clamp(0., 1.);
    let light = ratio(l)?.clamp(0., 1.);
    let c = (1. - (2. * light - 1.).abs()) * sat;
    let x = c * (1. - (h.rem_euclid(2.) - 1.).abs());
    let m = light - c / 2.;
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    Some(Color(byte(r + m), byte(g + m), byte(b + m)))
}
fn functional(value: &str) -> Option<Rgba> {
    let (name, args) = value.strip_suffix(')')?.split_once('(')?;
    let rgb = matches!(name, "rgb" | "rgba");
    if !rgb && !matches!(name, "hsl" | "hsla") {
        return None;
    }
    let legacy = args.contains(',');
    let (parts, alpha) = if legacy {
        if args.contains('/') {
            return None;
        }
        let items = args.split(',').map(str::trim).take(5).collect::<Vec<_>>();
        if !(3..=4).contains(&items.len()) {
            return None;
        }
        if rgb
            && items[..3]
                .iter()
                .any(|a| a.ends_with('%') != items[0].ends_with('%'))
        {
            return None;
        }
        ([items[0], items[1], items[2]], items.get(3).copied())
    } else {
        let (values, alpha) = args
            .split_once('/')
            .map_or((args, None), |(a, b)| (a, Some(b.trim())));
        let mut v = values.split_ascii_whitespace();
        let a = [v.next()?, v.next()?, v.next()?];
        if v.next().is_some() {
            return None;
        }
        (a, alpha)
    };
    let alpha = alpha.map_or(Some(255), |v| unit(v).map(byte))?;
    let [a, b, c] = parts;
    let color = if rgb {
        Color(component(a)?, component(b)?, component(c)?)
    } else {
        hsl(a, b, c)?
    };
    Some(Rgba { color, alpha })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_color_values_normalize_into_straight_srgb() {
        for (src, rgba) in [
            ("#369a", (51, 102, 153, 170)),
            ("#2060c080", (32, 96, 192, 128)),
            ("rgb(255 0 50% / 25%)", (255, 0, 128, 64)),
            ("rgba(255,0,0,0.5)", (255, 0, 0, 128)),
            ("rgb(120%,0%,-20%)", (255, 0, 0, 255)),
            ("hsl(-120deg 100% 50% / 50%)", (0, 0, 255, 128)),
            ("hsla(0.5turn, 100%, 50%, 0.25)", (0, 255, 255, 64)),
            ("transparent", (0, 0, 0, 0)),
        ] {
            let Rgba {
                color: Color(r, g, b),
                alpha,
            } = Rgba::parse(src).unwrap();
            assert_eq!((r, g, b, alpha), rgba, "{src}");
        }
        for invalid in [
            "rgb(1 2)",
            "rgb(1%,2,3)",
            "rgba(1,2,3/1)",
            "hsl(inf 0% 50%)",
            "hsl(0 100 50%)",
            "rgb(1 2 3 / NaN)",
            "rgb(1 2 3 / .5 .5)",
            "#ee",
        ] {
            assert!(Rgba::parse(invalid).is_none(), "{invalid}");
        }
    }
}
