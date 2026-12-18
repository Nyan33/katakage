//! The old software backend clips rectangles but not all rounded children. Cover only the four
//! 12-dip corner tiles, resolving inner and outer coverage together instead of stacking strokes.
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
pub const R: f32 = 12.;
fn cover(px: usize, py: usize, scale: f32) -> [u8; 4] {
    let r = R * scale;
    let inner = (R - 1.) * scale;
    let mut border = 0i32;
    let mut outside = 0i32;
    const N: i32 = 8;
    for i in 0..N {
        for j in 0..N {
            let x = (px as f32 + (i as f32 + 0.5) / N as f32 - r).min(0.);
            let y = (py as f32 + (j as f32 + 0.5) / N as f32 - r).min(0.);
            let d = x * x + y * y;
            if d > r * r {
                outside += 1
            } else if d > inner * inner {
                border += 1
            }
        }
    }
    let alpha = border + outside;
    if alpha == 0 {
        return [0; 4];
    };
    let mut c = [0; 4];
    for (i, (&edge, &bg)) in [0x49, 0x45, 0x48]
        .iter()
        .zip([0x1e, 0x1e, 0x1f].iter())
        .enumerate()
    {
        c[i] = ((border * edge + outside * bg + alpha / 2) / alpha) as u8;
    }
    c[3] = ((255 * alpha + N * N / 2) / (N * N)) as u8;
    c
}
pub fn corners(dpi: f32) -> Vec<Image> {
    let n = (R * dpi.clamp(1., 4.)).round() as usize;
    let scale = n as f32 / R;
    (0..4)
        .map(|i| {
            let mut b = SharedPixelBuffer::<Rgba8Pixel>::new(n as u32, n as u32);
            for (xy, p) in b.make_mut_bytes().chunks_exact_mut(4).enumerate() {
                let x = xy % n;
                let y = xy / n;
                p.copy_from_slice(&cover(
                    if i % 2 != 0 { n - 1 - x } else { x },
                    if i >= 2 { n - 1 - y } else { y },
                    scale,
                ));
            }
            Image::from_rgba8(b)
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mask_has_no_bright_edge_and_meets_inner_radius() {
        for s in [1., 1.25, 1.5, 2.] {
            let n = (R * s).round() as usize;
            assert_eq!(cover(0, 0, s), [30, 30, 31, 255]);
            assert_eq!(cover(n - 1, n - 1, s), [0; 4]);
            let mut partial = false;
            for y in 0..n {
                for x in 0..n {
                    let p = cover(x, y, s);
                    partial |= p[3] > 0 && p[3] < 255;
                    assert!(p[0] <= 0x49 && p[1] <= 0x45 && p[2] <= 0x48)
                }
            }
            assert!(partial)
        }
    }
}
