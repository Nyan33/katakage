use std::{
    fs,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
};
pub fn local(root: &Path, page: &Path, reference: &str) -> Result<PathBuf, String> {
    let reference = reference.split('#').next().unwrap_or("");
    if reference.is_empty() {
        return Ok(page.to_owned());
    }
    if reference.contains([':', '?', '\\', '%']) || Path::new(reference).is_absolute() {
        return Err("Only relative local references are supported".into());
    }
    if Path::new(reference).components().any(|c| {
        !matches!(
            c,
            Component::Normal(_) | Component::CurDir | Component::ParentDir
        )
    }) {
        return Err("Invalid local reference".into());
    }
    let resolved = page
        .parent()
        .ok_or("Missing document directory")?
        .join(reference)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !resolved.starts_with(root) || !resolved.is_file() {
        return Err("Resource outside fixture directory".into());
    }
    Ok(resolved)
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
            Self::png(&data)
        } else if data.starts_with(b"P3") {
            std::str::from_utf8(&data).ok().and_then(Self::p3)
        } else {
            None
        };
        decoded.ok_or_else(|| "Unsupported or invalid local PNG/P3 image".into())
    }
    fn png(data: &[u8]) -> Option<Self> {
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
        if !(1..=2048).contains(&w) || !(1..=2048).contains(&h) || w * h > 2_097_152 {
            return None;
        }
        let mut data = vec![0; r.output_buffer_size()];
        let info = r.next_frame(&mut data).ok()?;
        let (w, h) = (info.width as usize, info.height as usize);
        if !(1..=2048).contains(&w) || !(1..=2048).contains(&h) || w * h > 2_097_152 {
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
    fn ppm() {
        assert_eq!(
            Image::p3("P3 # fixture\n1 1 5\n5 2 0").unwrap().rgb,
            [255, 102, 0]
        );
        assert!(Image::p3("P3 1 1 1").is_none());
    }
}
