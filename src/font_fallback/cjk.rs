use super::Bitmap;
use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};
use std::{fs, io::Read, path::PathBuf, sync::OnceLock};

pub(super) fn is_japanese_script(c: char) -> bool {
    matches!(c as u32,
        0x3000..=0x30ff|0x31f0..=0x31ff|0x3400..=0x4dbf|0x4e00..=0x9fff|
        0xf900..=0xfaff|0xff61..=0xff9f|0x20000..=0x323af)
}
/// Check only known system font paths (or a font explicitly selected by the
/// process owner). HTML cannot choose a path, and no search/download is done.
pub(super) fn system_bytes() -> Option<&'static [u8]> {
    static SYSTEM: OnceLock<Option<Vec<u8>>> = OnceLock::new();
    SYSTEM
        .get_or_init(|| {
            let mut files = std::env::var_os("KATAKAGE_JAPANESE_FONT")
                .map(PathBuf::from)
                .into_iter()
                .collect::<Vec<_>>();
            #[cfg(target_os = "linux")]
            files.extend(
                [
                    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
                    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
                ]
                .into_iter()
                .map(PathBuf::from),
            );
            #[cfg(target_os = "windows")]
            if let Some(dir) = std::env::var_os("WINDIR") {
                let root = PathBuf::from(dir).join("Fonts");
                files.extend(
                    ["YuGothM.ttc", "msgothic.ttc", "meiryo.ttc"]
                        .into_iter()
                        .map(|p| root.join(p)),
                );
            }
            #[cfg(target_os = "macos")]
            if let Ok(entries) = fs::read_dir("/System/Library/Fonts") {
                let mut matching = entries
                    .filter_map(Result::ok)
                    .filter_map(|f| {
                        let name = f.file_name().to_string_lossy().to_lowercase();
                        let fits = name.ends_with(".ttc")
                            && (name.contains("hiragino")
                                || name.contains("ラギノ")
                                || name.contains("ラキ"));
                        fits.then(|| f.path())
                    })
                    .collect::<Vec<_>>();
                matching.sort();
                files.extend(matching.into_iter().take(6));
            }
            for path in files {
                let Ok(file) = fs::File::open(path) else {
                    continue;
                };
                let Ok(meta) = file.metadata() else { continue };
                let limit = 32 * 1024 * 1024;
                if !meta.is_file() || meta.len() == 0 || meta.len() > limit {
                    continue;
                }
                let mut bytes = Vec::with_capacity(meta.len() as usize);
                if file.take(limit + 1).read_to_end(&mut bytes).is_err()
                    || bytes.len() as u64 > limit
                {
                    continue;
                }
                if rustybuzz::Face::from_slice(&bytes, 0).is_some_and(|face| {
                    face.glyph_index('日').is_some() && face.glyph_index('あ').is_some()
                }) {
                    return Some(bytes);
                }
            }
            None
        })
        .as_deref()
}
pub(super) fn empty() -> Bitmap {
    Bitmap {
        metrics: fontdue::Metrics::default(),
        mask: vec![],
    }
}
struct Outline {
    path: PathBuilder,
    scale: f32,
    left: f32,
    top: f32,
}
impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path
            .move_to(x * self.scale - self.left, self.top - y * self.scale)
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path
            .line_to(x * self.scale - self.left, self.top - y * self.scale)
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(
            x1 * self.scale - self.left,
            self.top - y1 * self.scale,
            x * self.scale - self.left,
            self.top - y * self.scale,
        )
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.cubic_to(
            x1 * self.scale - self.left,
            self.top - y1 * self.scale,
            x2 * self.scale - self.left,
            self.top - y2 * self.scale,
            x * self.scale - self.left,
            self.top - y * self.scale,
        )
    }
    fn close(&mut self) {
        self.path.close()
    }
}
pub(super) fn raster(face: &rustybuzz::Face<'_>, id: u16, size: i32) -> Bitmap {
    let id = GlyphId(id);
    let Some(b) = face.glyph_bounding_box(id) else {
        return empty();
    };
    let scale = size as f32 / face.units_per_em() as f32;
    let left = (f32::from(b.x_min) * scale).floor();
    let top = (f32::from(b.y_max) * scale).ceil();
    let bottom = (f32::from(b.y_min) * scale).floor();
    let right = (f32::from(b.x_max) * scale).ceil();
    let (w, h) = ((right - left) as i32, (top - bottom) as i32);
    if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
        return empty();
    }
    let mut outline = Outline {
        path: PathBuilder::new(),
        scale,
        left,
        top,
    };
    if face.outline_glyph(id, &mut outline).is_none() {
        return empty();
    }
    let Some(path) = outline.path.finish() else {
        return empty();
    };
    let Some(mut map) = Pixmap::new(w as u32, h as u32) else {
        return empty();
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(255, 255, 255, 255);
    map.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    Bitmap {
        metrics: fontdue::Metrics {
            xmin: left as i32,
            ymin: bottom as i32,
            width: w as usize,
            height: h as usize,
            ..fontdue::Metrics::default()
        },
        mask: map.data().chunks_exact(4).map(|p| p[3]).collect(),
    }
}
