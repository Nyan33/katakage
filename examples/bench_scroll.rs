//! CPU-only scrolling through a generated, trusted 640-card document.
use katakage::{dom::Document, layout, paint::Surface};
use std::{fmt::Write, hint::black_box, path::Path, time::Instant};

fn main() -> Result<(), String> {
    let n = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(65)
        .clamp(20, 300);
    let mut html = "<style>body{background:#eee5df}.card{background:#fffaf6;border:1px solid #a48d97;border-radius:12px;padding:8px;margin:6px}p{margin:4px}</style>".to_string();
    for i in 0..640 {
        write!(html,"<section class='card'><p>Local record {i} · Café de lumière</p><p><a href='index.html'>Read detail</a> at coordinates for a reproducible frame.</p></section>").expect("format");
    }
    let source = Document::parse(&html)?;
    let sc = layout::layout(
        &source,
        900,
        Path::new("fixtures"),
        Path::new("fixtures/index.html"),
    );
    let max_off = (sc.height - 620).max(0);
    println!(
        "{} paint operations over {} CSS pixels; scrolling 900x620",
        sc.ops().len(),
        sc.height
    );
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut sample = vec![];
        for i in 0..n + 7 {
            let at = (i as i32 * 4421) % (max_off + 1);
            let start = Instant::now();
            let frame = Surface::render_at_scale(&sc, 620, at, scale);
            let elapsed = start.elapsed().as_secs_f64() * 1000.0;
            black_box(frame);
            if i >= 7 {
                sample.push(elapsed);
            }
        }
        sample.sort_by(f64::total_cmp);
        let percentile = |k: usize| sample[(k * n).div_ceil(100) - 1];
        println!(
            "{scale:.2}x ({n} samples): p50 {:.3}ms p95 {:.3}ms",
            percentile(50),
            percentile(95)
        );
    }
    println!("Sequential eight-CSS-pixel scroll steps on the same document:");
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut sample = [vec![], vec![]];
        let mut reused = Surface::render_at_scale(&sc, 620, 0, scale);
        for i in 1..n + 8 {
            let at = i as i32 * 8;
            for k in if i % 2 == 0 { [0, 1] } else { [1, 0] } {
                let start = Instant::now();
                match k {
                    0 => {
                        black_box(Surface::render_at_scale(&sc, 620, at, scale));
                    }
                    _ => {
                        assert!(matches!(
                            reused.scroll_to(&sc, at),
                            katakage::paint::ScrollPaint::Reused { .. }
                        ));
                        black_box(&reused);
                    }
                }
                if i >= 8 {
                    sample[k].push(start.elapsed().as_secs_f64() * 1000.0);
                }
            }
        }
        for (k, v) in sample.iter_mut().enumerate() {
            v.sort_by(f64::total_cmp);
            let name = ["full", "strip"][k];
            println!(
                "{scale:.2}x {name} ({n} samples): p50 {:.3}ms p95 {:.3}ms",
                v[(50 * n).div_ceil(100) - 1],
                v[(95 * n).div_ceil(100) - 1]
            );
        }
    }
    Ok(())
}
