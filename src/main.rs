use katakage::{dom::Document, layout, paint::Surface, resource};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
fn help() -> &'static str {
    "katakage FILE.html [--width 800] [--height 600] [--scroll 0] [--scale 1.0] [--out frame.png | frame.ppm] [--map hits.tsv] [--find TEXT] [--root DIRECTORY]\nRenders a trusted local document. Coordinates in link maps are document-relative."
}
fn run() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let first = args.next().ok_or(help())?;
    if first == "--help" || first == "-h" {
        println!("{}", help());
        return Ok(());
    }
    let page = PathBuf::from(first)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if !resource::is_html(&page) {
        return Err("Expected a local .html or .htm file".into());
    }
    let mut root = page.parent().ok_or("Missing directory")?.to_owned();
    let (mut width, mut height, mut scroll) = (800, 600, 0);
    let mut device_scale = 1.0;
    let mut out = PathBuf::from("frame.png");
    let mut map = None;
    let mut find = None;
    while let Some(k) = args.next() {
        let v = args.next().ok_or("Option needs a value")?;
        let num = || {
            v.to_str()
                .and_then(|t| t.parse::<i32>().ok())
                .ok_or("Invalid viewport number")
        };
        match k.to_str() {
            Some("--width") => width = num()?,
            Some("--height") => height = num()?,
            Some("--scroll") => scroll = num()?,
            Some("--scale") => {
                device_scale = v
                    .to_str()
                    .and_then(|v| v.parse::<f32>().ok())
                    .filter(|s| (0.5..=3.0).contains(s))
                    .ok_or("Device scale must be 0.5..=3.0")?;
            }
            Some("--out") => out = v.into(),
            Some("--map") => map = Some(PathBuf::from(v)),
            Some("--find") => {
                find = Some(v.into_string().map_err(|_| "Expected UTF-8 search text")?)
            }
            Some("--root") => root = PathBuf::from(v).canonicalize().map_err(|e| e.to_string())?,
            _ => return Err(format!("Unknown option: {k:?}")),
        }
    }
    if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) || scroll < 0 {
        return Err("Viewport must be 1..4096; scroll must be non-negative".into());
    }
    if !root.is_dir() || !page.starts_with(&root) {
        return Err("Document outside fixture root".into());
    }
    if let Some(path) = &map {
        if path.extension().and_then(|v| v.to_str()) != Some("tsv") {
            return Err("Map extension must be .tsv".into());
        }
    }
    let d = Document::parse(&resource::text(&page, 2_000_000)?)?;
    let scene = layout::layout_viewport_at_scale(&d, width, height, device_scale, &root, &page);
    let mut image = Surface::render_at_scale(&scene, height, scroll, device_scale);
    let matches = find.as_ref().map_or_else(Vec::new, |q| scene.find(q, 128));
    image.highlight(&matches, scene.height, scroll);
    let encoded = match out.extension().and_then(|s| s.to_str()) {
        Some("png") => image.png(),
        Some("ppm") => image.ppm(),
        _ => return Err("Output extension must be .png or .ppm".into()),
    };
    fs::write(&out, encoded).map_err(|e| e.to_string())?;
    if let Some(path) = map {
        if path == out {
            return Err("Map and image paths must be different".into());
        }
        let mut info = format!("height\t{}\n", scene.height);
        for (r, href) in &scene.links {
            if href.chars().any(|c| c.is_control()) {
                continue;
            }
            if let Ok(p) = resource::local(&root, &page, href) {
                if !resource::is_html(&p) {
                    continue;
                }
                if let Ok(p) = p.strip_prefix(&root) {
                    let dest = p.to_string_lossy();
                    if !dest.chars().any(|c| c.is_control()) {
                        info.push_str(&format!(
                            "link\t{}\t{}\t{}\t{}\t{}\n",
                            r.x, r.y, r.w, r.h, dest
                        ));
                    }
                }
            }
        }
        for h in scene.outline() {
            let fragment = h
                .fragment
                .as_deref()
                .filter(|s| !s.chars().any(|c| c.is_control()))
                .unwrap_or("");
            info.push_str(&format!(
                "heading\t{}\t{}\t{}\t{}\n",
                h.level, h.bounds.y, fragment, h.name
            ));
        }
        for (i, m) in matches.iter().enumerate() {
            for r in &m.bounds {
                info.push_str(&format!("find\t{i}\t{}\t{}\t{}\t{}\n", r.x, r.y, r.w, r.h));
            }
        }
        fs::write(path, info).map_err(|e| e.to_string())?
    }
    if find.is_some() {
        println!("{} visible-text matches", matches.len());
    }
    for w in &scene.warnings {
        eprintln!("{w}")
    }
    println!(
        "{}x{} | document height {} | {} paint operations | {}",
        image.width,
        image.height,
        scene.height,
        scene.ops().len(),
        Path::new(&out).display()
    );
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
