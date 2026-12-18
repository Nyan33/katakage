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
