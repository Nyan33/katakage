//! Local-only photos. The source is never edited. Persist only a reduced RGB JPEG, without EXIF.
use image::{
    codecs::jpeg::JpegEncoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage,
};
use std::{
    fs,
    io::{Cursor, Read},
    path::Path,
    sync::{Arc, OnceLock},
};
#[derive(Clone)]
pub struct Picture {
    pub image: Arc<RgbImage>,
    pub name: String,
}
impl Picture {
    pub fn builtin() -> Self {
        static ART: OnceLock<Arc<RgbImage>> = OnceLock::new();
        Self {
            image: ART
                .get_or_init(|| {
                    Arc::new(
                        image::load_from_memory_with_format(
                            include_bytes!("../assets/west-wall.jpg"),
                            ImageFormat::Jpeg,
                        )
                        .expect("builtin art checked at build/test time")
                        .to_rgb8(),
                    )
                })
                .clone(),
            name: "West Wall".into(),
        }
    }
    pub fn from_path(p: &Path) -> Result<Self, String> {
        let f = fs::File::open(p).map_err(|e| format!("Cannot open that photo: {e}"))?;
        if !f.metadata().map_err(|e| e.to_string())?.is_file() {
            return Err("Choose a regular PNG or JPEG file.".into());
        }
        const LIMIT: usize = 32 * 1024 * 1024;
        let mut data = Vec::new();
        f.take((LIMIT + 1) as u64)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() > LIMIT {
            return Err("Choose a photo under 32 MiB.".into());
        }
        let fmt =
            image::guess_format(&data).map_err(|_| "Choose a PNG or JPEG photo.".to_owned())?;
        if !matches!(fmt, ImageFormat::Jpeg | ImageFormat::Png) {
            return Err("Choose a PNG or JPEG photo.".into());
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(16384);
        limits.max_image_height = Some(16384);
        limits.max_alloc = Some(128 * 1024 * 1024);
        let mut reader = ImageReader::with_format(Cursor::new(&data), fmt);
        reader.limits(limits);
        let mut decoder = reader
            .into_decoder()
            .map_err(|_| "Cannot decode that photo.".to_owned())?;
        let (w, h) = decoder.dimensions();
        if w == 0
            || h == 0
            || u64::from(w) * u64::from(h) > 24_000_000
            || decoder.total_bytes() > 96 * 1024 * 1024
        {
            return Err("Choose a photo up to 24 megapixels.".into());
        }
        let orient = decoder
            .orientation()
            .map_err(|_| "Invalid photo orientation.")?;
        let mut decoded =
            DynamicImage::from_decoder(decoder).map_err(|_| "Incomplete or invalid photo.")?;
        decoded.apply_orientation(orient);
        if decoded.width() > 2560 || decoded.height() > 2560 {
            decoded = decoded.resize(2560, 2560, image::imageops::FilterType::Triangle)
        }
        let mut rgb = decoded.to_rgb8();
        if decoded.color().has_alpha() {
            for (dst, src) in rgb.pixels_mut().zip(decoded.to_rgba8().pixels()) {
                let a = src[3] as u32;
                for c in 0..3 {
                    dst[c] = ((src[c] as u32 * a + [30, 30, 31][c] * (255 - a) + 127) / 255) as u8
                }
            }
        }
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .filter(|c| !c.is_control())
            .take(96)
            .collect();
        Ok(Self {
            image: Arc::new(rgb),
            name,
        })
    }
    pub fn jpeg(&self) -> Result<Vec<u8>, String> {
        let mut out = vec![];
        JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&*self.image)
            .map_err(|e| e.to_string())?;
        Ok(out)
    }
    pub fn slint(&self) -> slint::Image {
        let (w, h) = self.image.dimensions();
        let mut b = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(w, h);
        b.make_mut_bytes().copy_from_slice(self.image.as_raw());
        slint::Image::from_rgb8(b)
    }
}
const LIGHT: [u8; 3] = [245, 241, 243];
const DARK: [u8; 3] = [27, 25, 27];
fn lum(c: [u8; 3]) -> f32 {
    fn lin(x: u8) -> f32 {
        let v = x as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}
fn ratio(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (a, b) = (lum(a), lum(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
fn mix(x: [u8; 3], target: u8, a: u8) -> [u8; 3] {
    x.map(|c| {
        ((u32::from(c) * (255 - u32::from(a)) + u32::from(target) * u32::from(a) + 127) / 255) as u8
    })
}
#[derive(Clone, Copy, Debug)]
pub struct Contrast {
    pub ink: [u8; 3],
    pub shade: u8,
    pub alpha: u8,
}
impl Contrast {
    pub fn light(&self) -> bool {
        self.ink == LIGHT
    }
}
// Use conservative extrema for every color channel (including bilinear neighbors) beneath the
// actual clock/greeting rectangle in the centered cover crop. This guards bright narrow stripes.
pub fn contrast(p: &Picture, screen: (f32, f32), bounds: (f32, f32, f32, f32)) -> Contrast {
    let (w, h) = screen;
    let (iw, ih) = p.image.dimensions();
    let scale = (w / iw as f32).max(h / ih as f32).max(0.001);
    let dx = (w - iw as f32 * scale) / 2.;
    let dy = (h - ih as f32 * scale) / 2.;
    let (x0, y0, x1, y1) = bounds;
    let to = |v: f32, offset: f32, max: u32, upper: bool| {
        let v = (v - offset) / scale;
        ((if upper { v.ceil() + 1. } else { v.floor() - 1. }) as i64).clamp(0, i64::from(max - 1))
            as u32
    };
    let (mut lo, mut hi) = ([255; 3], [0; 3]);
    for y in to(y0, dy, ih, false)..=to(y1, dy, ih, true) {
        for x in to(x0, dx, iw, false)..=to(x1, dx, iw, true) {
            let pixel = p.image.get_pixel(x, y);
            for c in 0..3 {
                lo[c] = lo[c].min(pixel[c]);
                hi[c] = hi[c].max(pixel[c]);
            }
        }
    }
    let required = |base: [u8; 3], ink: [u8; 3], shade: u8| -> u8 {
        let test = |a| {
            let v = mix(base, shade, a);
            let l = lum(v);
            let right_side = if shade == 0 {
                l <= lum(ink)
            } else {
                l >= lum(ink)
            };
            right_side && ratio(v, ink) >= 4.55
        };
        let (mut l, mut r) = (0u16, 255u16);
        while l < r {
            let m = (l + r) / 2;
            if test(m as u8) {
                r = m
            } else {
                l = m + 1
            }
        }
        l as u8
    };
    let a = required(hi, LIGHT, 0);
    let b = required(lo, DARK, 255);
    if a <= b {
        Contrast {
            ink: LIGHT,
            shade: 0,
            alpha: a,
        }
    } else {
        Contrast {
            ink: DARK,
            shade: 255,
            alpha: b,
        }
    }
}
// Soft outside the protected text area; full computed opacity across all glyphs.
pub fn scrim(plan: Contrast, w: usize, h: usize) -> slint::Image {
    let mut b = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(w as u32, h as u32);
    for (i, p) in b.make_mut_bytes().chunks_exact_mut(4).enumerate() {
        let x = i % w;
        let y = i / w;
        let dist = (x.min(w - 1 - x)).min(y.min(h - 1 - y)) as f32;
        let f = (dist / 16.).clamp(0., 1.);
        let ease = f * f * (3. - 2. * f);
        p.copy_from_slice(&[
            plan.shade,
            plan.shade,
            plan.shade,
            (plan.alpha as f32 * ease).round() as u8,
        ]);
    }
    slint::Image::from_rgba8(b)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_photo_copy_and_reset_leave_source_unchanged() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("favorite.png");
        let original = RgbImage::from_fn(160, 84, |x, y| image::Rgb([x as u8, y as u8, 17]));
        original.save(&src).unwrap();
        let input = fs::read(&src).unwrap();
        let photo = Picture::from_path(&src).unwrap();
        assert_eq!(photo.name, "favorite.png");
        let copy = d.path().join("wallpaper.jpg");
        crate::profile::atomic(&copy, &photo.jpeg().unwrap()).unwrap();
        assert_eq!(
            Picture::from_path(&copy).unwrap().image.dimensions(),
            (160, 84)
        );
        fs::remove_file(copy).unwrap();
        assert_eq!(input, fs::read(src).unwrap());
    }
    #[test]
    fn cropped_light_dark_and_mixed_reach_contrast() {
        for kind in 0..3 {
            let img = RgbImage::from_fn(160, 80, |x, _| {
                image::Rgb(if (kind == 0) || (kind == 2 && x < 80) {
                    [251; 3]
                } else {
                    [3; 3]
                })
            });
            let p = Picture {
                image: Arc::new(img),
                name: String::new(),
            };
            let plan = contrast(&p, (100., 100.), (22., 30., 78., 69.));
            if kind != 2 {
                assert_eq!(plan.alpha, 0);
                assert_eq!(plan.light(), kind == 1);
            } else {
                assert!(plan.alpha > 0);
            }
            for x in 60..100 {
                let c = p.image.get_pixel(x, 35).0;
                assert!(ratio(mix(c, plan.shade, plan.alpha), plan.ink) >= 4.5);
            }
        }
    }
    #[test]
    fn unrelated_bright_side_is_not_measured() {
        let img = RgbImage::from_fn(300, 100, |x, _| {
            image::Rgb(if x > 200 { [252; 3] } else { [12; 3] })
        });
        let p = Picture {
            image: Arc::new(img),
            name: String::new(),
        };
        let plan = contrast(&p, (100., 100.), (20., 30., 80., 65.));
        assert!(plan.light());
        assert_eq!(plan.alpha, 0)
    }
}
