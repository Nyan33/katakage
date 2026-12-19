use std::{
    fs,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
};
/// A user-selected local document location. No URL can widen the root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub fragment: Option<String>,
}
pub fn local(root: &Path, page: &Path, reference: &str) -> Result<PathBuf, String> {
    Ok(location(root, page, reference)?.path)
}
fn percent_decode(text: &str) -> Result<String, String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let code = bytes.get(i + 1..i + 3).ok_or("Malformed percent escape")?;
            let s = std::str::from_utf8(code).map_err(|_| "Malformed percent escape")?;
            out.push(u8::from_str_radix(s, 16).map_err(|_| "Malformed percent escape")?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "Malformed UTF-8 in reference".into())
}
pub fn location(root: &Path, page: &Path, reference: &str) -> Result<Location, String> {
    let (path, frag) = reference
        .split_once('#')
        .map_or((reference, None), |(p, f)| (p, Some(f)));
    let fragment = frag.map(percent_decode).transpose()?;
    if fragment
        .as_ref()
        .is_some_and(|s| s.chars().any(|c| c.is_control()))
    {
        return Err("Invalid document fragment".into());
    }
    if path.contains([':', '?', '\\']) || Path::new(path).is_absolute() {
        return Err("Only relative local references are supported".into());
    }
    let mut relative = PathBuf::new();
    for encoded in path.split('/').filter(|s| !s.is_empty()) {
        let d = percent_decode(encoded)?;
        if d.contains(['/', '\\', ':', '?', '%'])
            || d.chars().any(|c| c.is_control())
            || ((d == "." || d == "..") && d != encoded)
        {
            return Err("Invalid local reference".into());
        }
        relative.push(d);
    }
    if relative.is_absolute()
        || relative.components().any(|c| {
            !matches!(
                c,
                Component::Normal(_) | Component::CurDir | Component::ParentDir
            )
        })
    {
        return Err("Invalid local reference".into());
    }
    let file = if path.is_empty() {
        page.to_owned()
    } else {
        page.parent()
            .ok_or("Missing document directory")?
            .join(relative)
    };
    let resolved = file.canonicalize().map_err(|e| e.to_string())?;
    if !resolved.starts_with(root) || !resolved.is_file() {
        return Err("Resource outside fixture directory".into());
    }
    Ok(Location {
        path: resolved,
        fragment,
    })
}
pub fn is_html(path: &Path) -> bool {
    path.extension()
        .and_then(|v| v.to_str())
        .is_some_and(|v| v.eq_ignore_ascii_case("htm") || v.eq_ignore_ascii_case("html"))
}
pub fn text(path: &Path, limit: u64) -> Result<String, String> {
    String::from_utf8(bytes(path, limit)?).map_err(|e| e.to_string())
}
fn bytes(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let f = fs::File::open(path).map_err(|e| e.to_string())?;
    if !f.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Not a regular file".into());
    }
    let mut v = vec![];
    f.take(limit + 1)
        .read_to_end(&mut v)
        .map_err(|e| e.to_string())?;
    if v.len() as u64 > limit {
        return Err("Resource is too large".into());
    }
    Ok(v)
}
#[derive(Clone, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
    pub(crate) alpha: Option<Vec<u8>>,
}
impl Image {
    pub fn load(path: &Path) -> Result<Self, String> {
        let data = bytes(path, 8_000_000)?;
        let decoded = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            Self::png(&data, 2048)
        } else if data.starts_with(&[0xff, 0xd8]) {
            Self::jpeg(&data)
        } else if path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("svg"))
        {
            Self::svg(&data, 2048)
        } else if data.starts_with(b"P3") {
            std::str::from_utf8(&data).ok().and_then(Self::p3)
        } else {
            None
        };
        decoded.ok_or_else(|| "Unsupported or invalid local PNG/JPEG/P3/SVG image".into())
    }
    pub(crate) fn from_web(kind: crate::web_document::ImageMedia, bytes: &[u8]) -> Option<Self> {
        use crate::web_document::ImageMedia::*;
        match kind {
            Png if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => Self::png(bytes, 2048),
            Jpeg if bytes.starts_with(&[0xff, 0xd8]) => Self::jpeg(bytes),
            Svg => Self::svg(bytes, 2048),
            WebP if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => {
                Self::webp(bytes)
            }
            _ => None,
        }
    }
    /// Small static PNG or SVG used by the local shell's tab and shortcut icons.
    pub(crate) fn load_icon(path: &Path) -> Option<Self> {
        let data = bytes(path, 512 * 1024).ok()?;
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            Self::png(&data, 512)
        } else if path.extension()?.to_str()?.eq_ignore_ascii_case("svg") {
            Self::svg(&data, 512)
        } else {
            None
        }
    }
    fn webp(data: &[u8]) -> Option<Self> {
        // The core only accepts already received, static images. Do not
        // ask the decoder for animation, ICC, EXIF, or other metadata.
        let mut decoder = image_webp::WebPDecoder::new(Cursor::new(data)).ok()?;
        decoder.set_memory_limit(24 * 1024 * 1024);
        let (w, h) = decoder.dimensions();
        if decoder.is_animated()
            || !(1..=2048).contains(&w)
            || !(1..=2048).contains(&h)
            || w * h > 2_097_152
        {
            return None;
        }
        let count = (w * h) as usize;
        let transparent = decoder.has_alpha();
        let size = decoder.output_buffer_size()?;
        if size != count * if transparent { 4 } else { 3 } {
            return None;
        }
        let mut pixels = vec![0; size];
        decoder.read_image(&mut pixels).ok()?;
        let (rgb, alpha) = if transparent {
            let mut rgb = Vec::with_capacity(count * 3);
            let mut alpha = Vec::with_capacity(count);
            for rgba in pixels.chunks_exact(4) {
                rgb.extend_from_slice(&rgba[..3]);
                alpha.push(rgba[3]);
            }
            (rgb, Some(alpha))
        } else {
            (pixels, None)
        };
        Some(Self {
            width: w as usize,
            height: h as usize,
            rgb,
            alpha,
        })
    }
    fn jpeg(data: &[u8]) -> Option<Self> {
        use zune_jpeg::{
            zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
            JpegDecoder,
        };
        let opt = DecoderOptions::default()
            .set_max_width(2048)
            .set_max_height(2048)
            .set_use_unsafe(false)
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut dec = JpegDecoder::new_with_options(ZCursor::new(data), opt);
        dec.decode_headers().ok()?;
        let (w, h) = dec.output_dimensions()?;
        if !(1..=2048).contains(&w) || !(1..=2048).contains(&h) || w * h > 2_097_152 {
            return None;
        }
        let mut rgb = vec![0; w * h * 3];
        dec.decode_into(&mut rgb).ok()?;
        Some(Self {
            width: w,
            height: h,
            rgb,
            alpha: None,
        })
    }
    fn svg(data: &[u8], max_side: usize) -> Option<Self> {
        use resvg::{tiny_skia, usvg};
        // Read a small UTF-8 vector document, not SVGZ. Disable all nested
        // image resolution: the dependency's default resolver opens files.
        if data.len() > 512 * 1024 {
            return None;
        }
        let document = std::str::from_utf8(data).ok()?;
        let options = usvg::Options {
            image_href_resolver: usvg::ImageHrefResolver {
                resolve_data: Box::new(|_, _, _| None),
                resolve_string: Box::new(|_, _| None),
            },
            ..Default::default()
        };
        let tree = usvg::Tree::from_str(document, &options).ok()?;
        if tree.size().width() > max_side as f32 || tree.size().height() > max_side as f32 {
            return None;
        }
        let size = tree.size().to_int_size();
        let (w, h) = (size.width() as usize, size.height() as usize);
        if w * h > 2_097_152 {
            return None;
        }
        let mut raster = tiny_skia::Pixmap::new(size.width(), size.height())?;
        resvg::render(&tree, tiny_skia::Transform::default(), &mut raster.as_mut());
        let mut rgb = Vec::with_capacity(w * h * 3);
        let mut alpha = Vec::with_capacity(w * h);
        for px in raster.pixels() {
            let c = px.demultiply();
            rgb.extend([c.red(), c.green(), c.blue()]);
            alpha.push(c.alpha());
        }
        Some(Self {
            width: w,
            height: h,
            rgb,
            alpha: Some(alpha),
        })
    }
    fn png(data: &[u8], max_side: usize) -> Option<Self> {
        use png::ColorType::*;
        let mut d = png::Decoder::new_with_limits(
            Cursor::new(data),
            png::Limits {
                bytes: 24 * 1024 * 1024,
            },
        );
        d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = d.read_info().ok()?;
        let (w, h) = (r.info().width as usize, r.info().height as usize);
        if !(1..=max_side).contains(&w) || !(1..=max_side).contains(&h) || w * h > 2_097_152 {
            return None;
        }
        let mut data = vec![0; r.output_buffer_size()];
        let info = r.next_frame(&mut data).ok()?;
        let (w, h) = (info.width as usize, info.height as usize);
        if !(1..=max_side).contains(&w) || !(1..=max_side).contains(&h) || w * h > 2_097_152 {
            return None;
        }
        let mut rgb = Vec::with_capacity(w * h * 3);
        let mut alpha =
            matches!(info.color_type, Rgba | GrayscaleAlpha).then(|| Vec::with_capacity(w * h));
        let channels = info.color_type.samples();
        if info.bit_depth != png::BitDepth::Eight || info.buffer_size() != w * h * channels {
            return None;
        }
        for p in data.get(..info.buffer_size())?.chunks_exact(channels) {
            match info.color_type {
                Rgb | Rgba => rgb.extend_from_slice(&p[..3]),
                Grayscale | GrayscaleAlpha => rgb.extend_from_slice(&[p[0]; 3]),
                Indexed => return None,
            }
            if let Some(alpha) = &mut alpha {
                alpha.push(p[channels - 1]);
            }
        }
        Some(Self {
            width: w,
            height: h,
            rgb,
            alpha,
        })
    }
    pub fn p3(source: &str) -> Option<Self> {
        let mut words = source.lines().flat_map(|line| {
            line.split('#')
                .next()
                .unwrap_or("")
                .split_ascii_whitespace()
        });
        if words.next()? != "P3" {
            return None;
        }
        let w = words.next()?.parse::<usize>().ok()?;
        let h = words.next()?.parse::<usize>().ok()?;
        let max = words.next()?.parse::<u32>().ok()?;
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) || !(1..=65535).contains(&max) {
            return None;
        }
        let mut rgb = Vec::with_capacity(w * h * 3);
        for _ in 0..w * h * 3 {
            let n = words.next()?.parse::<u32>().ok()?;
            if n > max {
                return None;
            }
            rgb.push(((n * 255 + max / 2) / max) as u8)
        }
        if words.next().is_some() {
            return None;
        }
        Some(Self {
            width: w,
            height: h,
            rgb,
            alpha: None,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webp_only_decodes_bounded_static_pixels_and_preserves_alpha() {
        use crate::web_document::ImageMedia::WebP;
        use image_webp::{ColorType, WebPEncoder};
        let owned = [100, 160, 40, 128].repeat(35);
        let mut encoded = Vec::new();
        WebPEncoder::new(&mut encoded)
            .encode(&owned, 7, 5, ColorType::Rgba8)
            .unwrap();
        let image = Image::from_web(WebP, &encoded).unwrap();
        assert_eq!((image.width, image.height), (7, 5));
        assert_eq!(image.rgb, [100, 160, 40].repeat(35));
        assert_eq!(image.alpha.as_ref().unwrap(), &vec![128; 35]);
        let mut too_wide = Vec::new();
        WebPEncoder::new(&mut too_wide)
            .encode(&vec![128; 2050 * 3], 2050, 1, ColorType::Rgb8)
            .unwrap();
        assert!(Image::from_web(WebP, &too_wide).is_none());
        let ordinary_two_frame = "524946468800000057454250565038580a00000012000000060000040000414e494d06000000000000000000414e4d462a000000000000000000060000040000640000025650384c110000002f060001100750d09215a5808188e87f0000414e4d462a000000000000000000060000040000640000005650384c110000002f060001000750b2fe57a1ff8188e87f0000";
        let animation: Vec<_> = (0..ordinary_two_frame.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&ordinary_two_frame[i..i + 2], 16).unwrap())
            .collect();
        assert!(image_webp::WebPDecoder::new(Cursor::new(&animation))
            .unwrap()
            .is_animated());
        assert!(Image::from_web(WebP, &animation).is_none());
    }

    #[test]
    fn ppm() {
        assert_eq!(
            Image::p3("P3 # fixture\n1 1 5\n5 2 0").unwrap().rgb,
            [255, 102, 0]
        );
        assert!(Image::p3("P3 1 1 1").is_none());
    }
}
