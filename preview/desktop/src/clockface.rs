//! Clock-only outlines. Width is the font's `wdth` coordinate, never letter spacing or x scaling.
use crate::profile::{Face, Settings, TimeFormat};
use ab_glyph::{point, Font, FontRef, ScaleFont, VariableFont};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub digits: String,
    pub period: Option<&'static str>,
    pub greeting: &'static str,
}
pub fn stamp(h: u32, m: u32, format: TimeFormat, system_twelve: bool) -> Stamp {
    let twelve = format == TimeFormat::Twelve || (format == TimeFormat::System && system_twelve);
    let digits = if twelve {
        format!("{}:{m:02}", (h + 11) % 12 + 1)
    } else {
        format!("{h:02}:{m:02}")
    };
    Stamp {
        digits,
        period: if twelve {
            Some(if h < 12 { "AM" } else { "PM" })
        } else {
            None
        },
        greeting: match h {
            5..=11 => "Good morning",
            12..=17 => "Good afternoon",
            18..=21 => "Good evening",
            _ => "Welcome to the night shift.",
        },
    }
}
#[cfg(target_os = "linux")]
pub fn system_twelve() -> bool {
    if std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .split(':')
        .any(|s| s == "gnome" || s == "unity")
    {
        if let Ok(r) = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "clock-format"])
            .output()
        {
            if r.status.success() {
                match String::from_utf8_lossy(&r.stdout).trim() {
                    "'12h'" => return true,
                    "'24h'" => return false,
                    _ => {}
                }
            }
        }
    }
    // Read the user's LC_TIME without changing any process-global locale.
    unsafe {
        let loc = libc::newlocale(libc::LC_TIME_MASK, c"".as_ptr(), std::ptr::null_mut());
        if loc.is_null() {
            return false;
        }
        let p = libc::nl_langinfo_l(libc::T_FMT, loc);
        let result = if p.is_null() {
            false
        } else {
            let s = std::ffi::CStr::from_ptr(p).to_string_lossy();
            s.contains("%I") || s.contains("%l") || s.contains("%r") || s.contains("%p")
        };
        libc::freelocale(loc);
        result
    }
}
#[cfg(target_os = "windows")]
pub fn system_twelve() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocaleInfoEx(locale: *const u16, ty: u32, data: *mut u16, len: i32) -> i32;
    }
    let mut out = [0u16; 4];
    unsafe {
        GetLocaleInfoEx(std::ptr::null(), 0x23, out.as_mut_ptr(), out.len() as i32) > 0
            && out[0] == b'0' as u16
    }
}
#[cfg(target_os = "macos")]
pub fn system_twelve() -> bool {
    use std::ffi::{c_char, c_void, CStr};
    type Ref = *const c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFLocaleCopyCurrent() -> Ref;
        fn CFStringCreateWithCString(alloc: Ref, text: *const c_char, encoding: u32) -> Ref;
        fn CFDateFormatterCreateDateFormatFromTemplate(
            alloc: Ref,
            format: Ref,
            options: u64,
            locale: Ref,
        ) -> Ref;
        fn CFStringGetCString(s: Ref, out: *mut c_char, size: isize, encoding: u32) -> u8;
        fn CFRelease(r: Ref);
    }
    const UTF8: u32 = 0x08000100;
    unsafe {
        let loc = CFLocaleCopyCurrent();
        let template = CFStringCreateWithCString(std::ptr::null(), c"j".as_ptr(), UTF8);
        if loc.is_null() || template.is_null() {
            if !loc.is_null() {
                CFRelease(loc)
            }
            if !template.is_null() {
                CFRelease(template)
            }
            return false;
        }
        let pattern =
            CFDateFormatterCreateDateFormatFromTemplate(std::ptr::null(), template, 0, loc);
        let mut out = [0i8; 128];
        let ok =
            !pattern.is_null() && CFStringGetCString(pattern, out.as_mut_ptr(), 128, UTF8) != 0;
        let result = ok
            && CStr::from_ptr(out.as_ptr())
                .to_bytes()
                .iter()
                .any(|b| matches!(*b, b'h' | b'K'));
        if !pattern.is_null() {
            CFRelease(pattern)
        }
        CFRelease(template);
        CFRelease(loc);
        result
    }
}
#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub fn system_twelve() -> bool {
    false
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}
impl Mask {
    fn blank(w: usize, h: usize) -> Self {
        Self {
            w,
            h,
            data: vec![0; w * h],
        }
    }
    fn set(&mut self, x: i32, y: i32, v: u8) {
        if x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h {
            let p = &mut self.data[y as usize * self.w + x as usize];
            *p = (*p).max(v)
        }
    }
    pub fn ink(&self, color: [u8; 3]) -> Image {
        let mut b = SharedPixelBuffer::<Rgba8Pixel>::new(self.w as u32, self.h as u32);
        for (p, &a) in b.make_mut_bytes().chunks_exact_mut(4).zip(&self.data) {
            p.copy_from_slice(&[color[0], color[1], color[2], a]);
        }
        Image::from_rgba8(b)
    }
}
fn face(f: Face, w: i32, width: i32) -> FontRef<'static> {
    let data: &[u8] = match f {
        Face::Round => include_bytes!("../assets/fonts/Round.ttf"),
        Face::Editorial if w >= 600 => include_bytes!("../assets/fonts/EditorialBold.ttf"),
        Face::Editorial => include_bytes!("../assets/fonts/Editorial.ttf"),
        Face::Handwritten => include_bytes!("../assets/fonts/Handwritten.ttf"),
        Face::Poster => include_bytes!("../assets/fonts/Poster.ttf"),
        Face::Mono => include_bytes!("../assets/fonts/Mono.ttf"),
        _ => include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    };
    let mut f =
        FontRef::try_from_slice(data).expect("clock font must be verified by the font tests");
    f.set_variation(b"wght", w as f32);
    f.set_variation(b"wdth", width as f32);
    f
}
pub fn axis(f: Face) -> (bool, bool) {
    let font = face(f, 500, 100);
    let vars = font.variations();
    (
        vars.iter().any(|x| &x.tag == b"wght"),
        vars.iter().any(|x| &x.tag == b"wdth"),
    )
}
// All digits receive a stable advance per face/axis, but their outlines remain the actual font's.
fn font_mask(font: &FontRef<'static>, text: &str, ink_h: f32) -> Mask {
    let mut miny = 0.;
    let mut maxy = 0.;
    for c in "0123456789AMP".chars() {
        if let Some(g) = font.outline_glyph(font.glyph_id(c).with_scale(160.)) {
            let bb = g.px_bounds();
            miny = f32::min(miny, bb.min.y);
            maxy = f32::max(maxy, bb.max.y)
        }
    }
    let scale = 160. * ink_h / (maxy - miny).max(1.);
    let scaled = font.as_scaled(scale);
    let digit = (0..=9)
        .map(|d| scaled.h_advance(scaled.glyph_id(char::from(b'0' + d))))
        .fold(1., f32::max);
    let advance = |c: char| {
        if c.is_ascii_digit() {
            digit
        } else {
            scaled.h_advance(scaled.glyph_id(c))
        }
    };
    let pad = (ink_h * 0.09).ceil();
    let mut b = Mask::blank(
        (text.chars().map(advance).sum::<f32>() + 2. * pad).ceil() as usize,
        (ink_h + 2. * pad + 2.).ceil() as usize,
    );
    let baseline = pad - miny * scale / 160.;
    let mut x = pad;
    for c in text.chars() {
        let id = scaled.glyph_id(c);
        let actual = scaled.h_advance(id);
        if let Some(g) = font.outline_glyph(
            id.with_scale_and_position(scale, point(x + (advance(c) - actual) / 2., baseline)),
        ) {
            let r = g.px_bounds();
            g.draw(|dx, dy, a| {
                b.set(
                    r.min.x as i32 + dx as i32,
                    r.min.y as i32 + dy as i32,
                    (255. * a).round() as u8,
                )
            })
        }
        x += advance(c)
    }
    b
}
const PIX: [[u8; 7]; 10] = [
    [14, 27, 27, 27, 27, 27, 14],
    [4, 12, 4, 4, 4, 4, 14],
    [14, 17, 1, 6, 8, 16, 31],
    [30, 1, 1, 14, 1, 1, 30],
    [2, 6, 10, 18, 31, 2, 2],
    [31, 16, 16, 30, 1, 1, 30],
    [14, 16, 16, 30, 17, 17, 14],
    [31, 1, 2, 4, 4, 8, 8],
    [14, 17, 17, 14, 17, 17, 14],
    [14, 17, 17, 15, 1, 1, 14],
];
const SEG: [u8; 10] = [
    0b0111111, 0b0000110, 0b1011011, 0b1001111, 0b1100110, 0b1101101, 0b1111101, 0b0000111,
    0b1111111, 0b1101111,
];
fn digital(kind: Face, text: &str, h: f32) -> Mask {
    let unit = if kind == Face::Pixel { h / 7. } else { h / 14. };
    let adv = |c| match (kind, c) {
        (Face::Pixel, ':') => 3.,
        (Face::Pixel, _) => 6.,
        (_, ':') => 5.,
        _ => 10.,
    };
    let mut b = Mask::blank(
        (text.chars().map(adv).sum::<f32>() * unit).ceil() as usize,
        h.ceil() as usize,
    );
    let mut start = 0.;
    for c in text.chars() {
        let dest = adv(c) * unit;
        let xs = start as usize;
        for y in 0..b.h {
            for x in xs..((start + dest).ceil() as usize).min(b.w) {
                let mut a = 0;
                for yy in [0.25, 0.75] {
                    for xx in [0.25, 0.75] {
                        let gx = (x as f32 + xx - start) / unit;
                        let gy = (y as f32 + yy) / unit;
                        let hit = if kind == Face::Pixel {
                            let (cx, cy) = (gx.floor() as i32, gy.floor() as i32);
                            if c == ':' {
                                cx == 1 && (cy == 2 || cy == 5)
                            } else {
                                c.to_digit(10).is_some_and(|n| {
                                    (0..5).contains(&cx)
                                        && (0..7).contains(&cy)
                                        && PIX[n as usize][cy as usize] & (1 << (4 - cx)) != 0
                                })
                            }
                        } else if c == ':' {
                            (1. ..3.).contains(&gx)
                                && ((3.5..5.5).contains(&gy) || (8.5..10.5).contains(&gy))
                        } else {
                            let bits = c.to_digit(10).map(|n| SEG[n as usize]).unwrap_or(0);
                            let horiz = |dy: f32| {
                                (gx - 4.5).abs() + (gy - dy).abs() <= 3.7 && (gy - dy).abs() <= 0.75
                            };
                            let vert = |dx: f32, dy: f32| {
                                (gx - dx).abs() + (gy - dy).abs() <= 2.95 && (gx - dx).abs() <= 0.75
                            };
                            let hits = [
                                horiz(0.85),
                                vert(8., 3.8),
                                vert(8., 10.1),
                                horiz(13.1),
                                vert(1., 10.1),
                                vert(1., 3.8),
                                horiz(7.),
                            ];
                            hits.iter()
                                .enumerate()
                                .any(|(i, &on)| on && (bits >> i) & 1 == 1)
                        };
                        a += hit as u32;
                    }
                }
                b.set(x as i32, y as i32, (a * 255 / 4) as u8);
            }
        }
        start += dest;
    }
    b
}
pub fn render(s: &Settings, text: &str, period: Option<&str>, ink_h: f32) -> Mask {
    let h = ink_h.clamp(12., 330.);
    let digits = if matches!(s.face, Face::Pixel | Face::Led) {
        digital(s.face, text, h)
    } else {
        font_mask(&face(s.face, s.weight, s.width), text, h)
    };
    if let Some(p) = period {
        let small = font_mask(&face(Face::Sans, 400, 100), p, h * 0.23);
        let gap = (h * 0.06).ceil() as usize;
        let mut all = Mask::blank(digits.w + gap + small.w, digits.h.max(small.h));
        for y in 0..digits.h {
            all.data[y * all.w..y * all.w + digits.w]
                .copy_from_slice(&digits.data[y * digits.w..(y + 1) * digits.w]);
        }
        for y in 0..small.h {
            let at = (digits.h - small.h + y) * all.w + digits.w + gap;
            all.data[at..at + small.w].copy_from_slice(&small.data[y * small.w..(y + 1) * small.w]);
        }
        all
    } else {
        digits
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_boundary() {
        assert_eq!(stamp(0, 5, TimeFormat::System, true).digits, "12:05");
        assert_eq!(stamp(12, 5, TimeFormat::Twelve, false).period, Some("PM"));
        assert_eq!(stamp(0, 5, TimeFormat::System, false).digits, "00:05");
        assert_eq!(stamp(23, 9, TimeFormat::TwentyFour, true).period, None);
    }
    #[test]
    fn eight_distinct_rasterized_faces_and_real_axes() {
        let mut frames = std::collections::BTreeSet::new();
        for f in Face::ALL {
            let s = Settings {
                face: f,
                ..Default::default()
            };
            let a = render(&s, "23:42", None, 64.);
            assert!(a.data.iter().any(|c| *c > 210));
            assert!(frames.insert(a.data));
        }
        assert_eq!(axis(Face::Round), (true, true));
        assert_eq!(axis(Face::Handwritten), (true, false));
        assert_eq!(axis(Face::Pixel), (false, false));
        let a = Settings {
            face: Face::Round,
            width: 75,
            ..Default::default()
        };
        let b = Settings {
            width: 125,
            ..a.clone()
        };
        let small = render(&a, "8", None, 80.);
        let wide = render(&b, "8", None, 80.);
        assert!(wide.w > small.w);
        let altered = render(
            &Settings {
                weight: 700,
                ..b.clone()
            },
            "8",
            None,
            80.,
        );
        assert_ne!(wide.data, altered.data);
    }
}
