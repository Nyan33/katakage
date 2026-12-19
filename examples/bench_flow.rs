//! CPU-only reflow probe, with no cross-tab text cache, I/O or native compositor.
use katakage::{dom::Document, layout};
use std::{fmt::Write, hint::black_box, path::Path, time::Instant};

fn main() -> Result<(), String> {
    let count = std::env::args()
        .nth(1)
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(60)
        .clamp(20, 200);
    let mode = std::env::args().nth(2).unwrap_or_else(|| "mixed".into());
    let mut html = "<style>section{font-family:serif}code{font-family:monospace}strong{font-weight:bold}</style>".to_owned();
    for i in 0..96 {
        if mode == "default" {
            write!(html,"<article><p>Plain notebook row {i} about menus, a folder, a tab, and an independent application with ordinary text.</p></article>").unwrap();
            continue;
        }
        if mode == "unique" {
            write!(html, "<section><p>").unwrap();
            for j in 0..28 {
                write!(html, "測定記録{i}項目{j} stone{i}-{j} ").unwrap();
            }
            write!(html, "</p></section>").unwrap();
            continue;
        }
        write!(html,"<section><h2>Record {i}</h2><p>雨の日に日本語の本を図書館で読みます。片陰とカタカナ。 A small reading room behind the <strong>corner café</strong>, with <code>catalogue-29</code> on the shelves. There are several words even on a narrow device.</p></section>").unwrap();
    }
    let doc = Document::parse(&html)?;
    let dir = Path::new("fixtures");
    let page = dir.join("index.html");
    let mut sample = vec![];
    let mut ops = [0; 2];
    for i in 0..count + 8 {
        let w = if i % 2 == 0 { 900 } else { 390 };
        let t = Instant::now();
        let sc = layout::layout_viewport(black_box(&doc), w, 620, dir, &page);
        let ms = t.elapsed().as_secs_f64() * 1000.;
        ops[i % 2] = black_box(&sc).ops().len();
        if i >= 8 {
            sample.push(ms);
        }
    }
    sample.sort_by(f64::total_cmp);
    let p = |q: usize| sample[(count * q).div_ceil(100) - 1];
    println!(
        "{mode}: {count} reflows at 900/390×620, {} / {} operations; CPU layout p50 {:.3}ms p95 {:.3}ms",
        ops[0],
        ops[1],
        p(50),
        p(95)
    );
    Ok(())
}
