//! Repeatable single-process probe for small trusted local fixture workloads.
use katakage::{paint::Surface, view::View};
use std::{
    hint::black_box,
    path::Path,
    time::{Duration, Instant},
};
fn describe(label: &str, mut x: Vec<Duration>) {
    x.sort_unstable();
    let pos =
        |n: usize| x[((n * x.len()).div_ceil(100) - 1).min(x.len() - 1)].as_secs_f64() * 1000.;
    println!("{label:<23} p50 {:8.3} ms  p95 {:8.3} ms", pos(50), pos(95));
}
fn main() -> Result<(), String> {
    let count = std::env::args()
        .nth(1)
        .and_then(|a| a.parse::<usize>().ok())
        .unwrap_or(60)
        .clamp(10, 1000);
    let root = Path::new("fixtures");
    let page = Path::new("workbench/cards.html");
    let view = View::open_in(root, page)?;
    let mut opens = Vec::new();
    let mut layouts = Vec::new();
    let mut paints = Vec::new();
    let mut totals = Vec::new();
    for i in 0..(count + 5) {
        let t = Instant::now();
        let opened = View::open_in(root, page)?;
        let elapsed = t.elapsed();
        black_box(opened);
        let at = Instant::now();
        let width = if i % 2 == 0 { 900 } else { 390 };
        let scene = view.layout(width);
        let layout_done = at.elapsed();
        let t = Instant::now();
        let bitmap = Surface::render(&scene, 620, 0);
        let paint = t.elapsed();
        black_box(bitmap);
        if i >= 5 {
            opens.push(elapsed);
            layouts.push(layout_done);
            paints.push(paint);
            totals.push(at.elapsed());
        }
    }
    println!("{count} samples; process already running; 390/900x620, release build recommended. Not an open-web benchmark.");
    describe("new View (warm OS)", opens);
    describe("cached asset layout", layouts);
    describe("CPU raster frame", paints);
    describe("resize through frame", totals);
    Ok(())
}
