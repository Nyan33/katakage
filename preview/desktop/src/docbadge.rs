//! A local, deterministic fallback when a document does not supply an icon.
//! No external icon service, identifier upload or invented brand logos.
use slint::Color;
#[derive(Clone)]
pub struct Badge {
    pub letter: String,
    pub paper: Color,
    pub ink: Color,
}
const PALETTE: [([u8; 3], [u8; 3]); 6] = [
    ([72, 47, 57], [255, 182, 202]),
    ([64, 55, 45], [245, 214, 172]),
    ([48, 58, 69], [192, 213, 237]),
    ([48, 60, 55], [194, 220, 206]),
    ([60, 55, 66], [221, 202, 232]),
    ([55, 54, 56], [228, 223, 226]),
];
fn color([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgb_u8(r, g, b)
}
pub fn short(title: &str) -> &str {
    let v = title
        .split_once(" / ")
        .map(|(a, _)| a)
        .unwrap_or(title)
        .trim();
    if v.is_empty() {
        title.trim()
    } else {
        v
    }
}
pub fn make(title: &str, address: &str) -> Badge {
    let name = short(title);
    let initial = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .and_then(|c| c.to_uppercase().next())
        .unwrap_or('·');
    let key = address.split('#').next().unwrap_or(address);
    let hash = key.as_bytes().iter().fold(2_166_136_261u32, |h, b| {
        (h ^ (*b as u32)).wrapping_mul(16_777_619)
    });
    let (paper, ink) = PALETTE[hash as usize % PALETTE.len()];
    Badge {
        letter: initial.to_string(),
        paper: color(paper),
        ink: color(ink),
    }
}
/// Render the existing browser monogram for a native app window without a
/// declared local favicon. It never requests an icon service or reads the host fonts.
pub fn native_icon(title: &str, address: &str) -> slint::Image {
    use ab_glyph::{point, Font, FontRef};
    use slint::{Rgba8Pixel, SharedPixelBuffer};
    let mark = make(title, address);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(64, 64);
    let pixels = buffer.make_mut_bytes();
    let paper = [mark.paper.red(), mark.paper.green(), mark.paper.blue()];
    let ink = [mark.ink.red(), mark.ink.green(), mark.ink.blue()];
    for y in 0..64usize {
        for x in 0..64usize {
            let dx = (12.0 - (x.min(63 - x) as f32 + 0.5)).max(0.0);
            let dy = (12.0 - (y.min(63 - y) as f32 + 0.5)).max(0.0);
            let alpha = (12.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            let i = (y * 64 + x) * 4;
            pixels[i..i + 3].copy_from_slice(&paper);
            pixels[i + 3] = (alpha * 255.).round() as u8;
        }
    }
    let mut ch = mark.letter.chars().next().unwrap_or('K');
    let fonts = [
        include_bytes!("../assets/fonts/Inter-Bold.ttf").as_slice(),
        include_bytes!("../../../assets/katakage-local-japanese.otf").as_slice(),
    ];
    let font = fonts
        .into_iter()
        .filter_map(|f| FontRef::try_from_slice(f).ok())
        .find(|f| f.glyph_id(ch).0 != 0)
        .unwrap_or_else(|| {
            ch = 'K';
            FontRef::try_from_slice(fonts[0]).expect("bundled Inter")
        });
    // Position using true ink bounds, not glyph advance, so narrow / italic letters center.
    let g = font
        .glyph_id(ch)
        .with_scale_and_position(42., point(0., 0.));
    if let Some(outline) = font.outline_glyph(g.clone()) {
        let bounds = outline.px_bounds();
        let mut glyph = g;
        glyph.position = point(
            (64. - bounds.width()) / 2. - bounds.min.x,
            (64. - bounds.height()) / 2. - bounds.min.y,
        );
        if let Some(outline) = font.outline_glyph(glyph) {
            let bb = outline.px_bounds();
            outline.draw(|x, y, a| {
                let x = bb.min.x as i32 + x as i32;
                let y = bb.min.y as i32 + y as i32;
                if (0..64).contains(&x) && (0..64).contains(&y) {
                    let i = (y as usize * 64 + x as usize) * 4;
                    for c in 0..3 {
                        pixels[i + c] = (paper[c] as f32
                            + (ink[c] as f32 - paper[c] as f32) * a.clamp(0., 1.))
                        .round() as u8;
                    }
                }
            });
        }
    }
    slint::Image::from_rgba8(buffer)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_monograms_and_legible_palette() {
        assert_eq!(short("  Lightwell / Field Notes"), "Lightwell");
        assert_eq!(make("«чертёж»", "a.html").letter, "Ч");
        assert_eq!(
            make("図書室", "a.html#here").paper,
            make("図書室", "a.html#there").paper
        );
        fn luminance(c: [u8; 3]) -> f64 {
            c.into_iter()
                .zip([0.2126, 0.7152, 0.0722])
                .map(|(x, w)| {
                    let x = x as f64 / 255.;
                    w * if x <= 0.04045 {
                        x / 12.92
                    } else {
                        ((x + 0.055) / 1.055).powf(2.4)
                    }
                })
                .sum()
        }
        for (p, i) in PALETTE {
            assert!((luminance(i) + 0.05) / (luminance(p) + 0.05) > 4.5);
        }
    }
}
