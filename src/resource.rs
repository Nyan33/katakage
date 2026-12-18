use std::{
    fs,
    io::Read,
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
    String::from_utf8(v).map_err(|e| e.to_string())
}
#[derive(Clone, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}
impl Image {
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
