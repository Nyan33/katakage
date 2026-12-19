use crate::{
    css::Color,
    font, font_fallback,
    layout::{Op, Rect, Scene},
};
use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
};
fn blend(fg: u8, bg: u8, alpha: u32) -> u8 {
    ((u32::from(fg) * alpha + u32::from(bg) * (255 - alpha) + 127) / 255) as u8
}
fn opacity(coverage: u32, amount: u8) -> u32 {
    (coverage * u32::from(amount) + 127) / 255
}
fn coverage(x: i32, y: i32, w: i32, h: i32, r: i32) -> u32 {
    if x < 0 || y < 0 || x >= w || y >= h {
        return 0;
    }
    if r <= 0 {
        return 255;
    }
    let dx = r as f32 - (x.min(w - 1 - x) as f32 + 0.5);
    let dy = r as f32 - (y.min(h - 1 - y) as f32 + 0.5);
    if dx <= 0. || dy <= 0. {
        return 255;
    }
    ((r as f32 + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.) * 255.).round() as u32
}
#[derive(Clone, Copy)]
struct Scale(f64);
impl Scale {
    fn new(width: i32, height: i32, requested: f32) -> Self {
        let q = if requested.is_finite() && requested > 0.0 {
            f64::from(requested).clamp(0.5, 3.0)
        } else {
            1.0
        };
        Self(q.min(4096.0 / f64::from(width.max(height))))
    }
    fn px(self, logical: i32) -> i32 {
        (f64::from(logical) * self.0 + 0.5).floor() as i32
    }
    fn rect(self, r: Rect, scroll: i32) -> Rect {
        let x = self.px(r.x);
        let y = self.px(r.y.saturating_sub(scroll));
        Rect {
            x,
            y,
            w: self.px(r.x.saturating_add(r.w)).saturating_sub(x),
            h: self
                .px(r.y.saturating_add(r.h).saturating_sub(scroll))
                .saturating_sub(y),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollPaint {
    Unchanged,
    Reused { repainted_rows: usize },
    Full,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintFailure {
    Superseded,
    BudgetExceeded,
}
struct PaintGuard<'a> {
    canceled: Option<&'a AtomicBool>,
    pixels: Option<Cell<usize>>,
}
impl PaintGuard<'_> {
    fn check(&self) -> Result<(), PaintFailure> {
        if self
            .canceled
            .is_some_and(|stop| stop.load(Ordering::Acquire))
        {
            Err(PaintFailure::Superseded)
        } else {
            Ok(())
        }
    }
    fn charge(&self, amount: usize) -> Result<(), PaintFailure> {
        if let Some(left) = &self.pixels {
            let Some(remainder) = left.get().checked_sub(amount) else {
                return Err(PaintFailure::BudgetExceeded);
            };
            left.set(remainder);
        }
        Ok(())
    }
}
fn visible_pixels(rect: Rect, width: usize, first: usize, last: usize) -> usize {
    let width = width as i32;
    let (a, b) = (first as i32, last as i32);
    let left = rect.x.clamp(0, width);
    let top = rect.y.clamp(a, b);
    let right = rect.x.saturating_add(rect.w).clamp(0, width);
    let bottom = rect.y.saturating_add(rect.h).clamp(a, b);
    ((right - left).max(0) as usize) * ((bottom - top).max(0) as usize)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct RenderKey {
    layout: u64,
    width: i32,
    height: i32,
    canvas: Option<Color>,
}
impl RenderKey {
    fn new(sc: &Scene) -> Self {
        Self {
            layout: sc.text_epoch,
            width: sc.width,
            height: sc.height,
            canvas: sc.canvas,
        }
    }
}

pub struct Surface {
    pub width: usize,
    pub height: usize,
    pub bytes: Vec<u8>,
    logical_height: i32,
    requested_scale: f32,
    scale: Scale,
    key: RenderKey,
    logical_scroll: i32,
    overlay: bool,
    clip_y0: i32,
    clip_y1: i32,
}
impl Surface {
    pub fn render(sc: &Scene, height: i32, scroll: i32) -> Self {
        Self::render_at_scale(sc, height, scroll, 1.0)
    }
    /// Paint at device resolution without regenerating the logical page.
    /// The effective ratio is uniform and reduced to fit 4096x4096 pixels.
    /// Hit testing, scroll, selections and find rectangles stay in CSS pixels.
    pub fn render_at_scale(sc: &Scene, height: i32, scroll: i32, scale: f32) -> Self {
        Self::render_mode(sc, height, scroll, scale, true)
    }
    /// Exact dimensions a surface will allocate. Also used by independent
    /// first-paint admission before accepting a child pixel receipt.
    pub fn pixel_dimensions(width: i32, height: i32, requested: f32) -> (usize, usize) {
        let w = width.clamp(1, 4096);
        let h = height.clamp(1, 4096);
        let scale = Scale::new(w, h, requested);
        (
            scale.px(w).clamp(1, 4096) as usize,
            scale.px(h).clamp(1, 4096) as usize,
        )
    }
    pub fn device_scale(&self) -> f32 {
        self.scale.0 as f32
    }
    /// Paint only the in-scope frame, never return a partially painted
    /// surface. This separate admission budget is used by the web worker.
    pub fn render_while_current(
        sc: &Scene,
        height: i32,
        scroll: i32,
        device_scale: f32,
        canceled: &AtomicBool,
    ) -> Result<Self, PaintFailure> {
        let mut guard = PaintGuard {
            canceled: Some(canceled),
            pixels: None,
        };
        guard.check()?;
        let mut out = Self::blank(sc, height, scroll, device_scale);
        let frame = out.width * out.height;
        // Bound cumulative visible drawing, including overdraw, not only
        // framebuffer dimensions. Give very large viewports their own budget.
        guard.pixels = Some(Cell::new(24_000_000usize.max(frame.saturating_mul(8))));
        let rows = out.height;
        out.paint_region_guarded(sc, 0, rows, true, &guard)?;
        guard.check()?;
        Ok(out)
    }
    fn render_mode(sc: &Scene, height: i32, scroll: i32, device_scale: f32, indexed: bool) -> Self {
        let mut out = Self::blank(sc, height, scroll, device_scale);
        out.paint_region(sc, 0, out.height, indexed);
        out
    }
    fn blank(sc: &Scene, height: i32, scroll: i32, device_scale: f32) -> Self {
        let logical_height = height.clamp(1, 4096);
        let logical_width = sc.width.clamp(1, 4096);
        let scale = Scale::new(logical_width, logical_height, device_scale);
        let h = scale.px(logical_height).clamp(1, 4096) as usize;
        let w = scale.px(logical_width).clamp(1, 4096) as usize;
        Self {
            width: w,
            height: h,
            bytes: vec![255; w * h * 3],
            logical_height,
            requested_scale: device_scale,
            scale,
            key: RenderKey::new(sc),
            logical_scroll: scroll.clamp(0, (sc.height - logical_height).max(0)),
            overlay: false,
            clip_y0: 0,
            clip_y1: h as i32,
        }
    }
    /// Repaint a clean frame after scrolling. When the phase of the physical
    /// pixel grid is unchanged, overlapping rows are copied and only the
    /// exposed strip is rasterized. A different layout, a painted overlay or a
    /// fractional device-pixel step forces a clean repaint.
    ///
    /// Bytes are still externally readable; callers should not edit them if
    /// they plan to reuse the frame for scrolling.
    pub fn scroll_to(&mut self, sc: &Scene, scroll: i32) -> ScrollPaint {
        let key = RenderKey::new(sc);
        let w = self.scale.px(sc.width.clamp(1, 4096)).clamp(1, 4096) as usize;
        let h = self.scale.px(self.logical_height).clamp(1, 4096) as usize;
        if key != self.key || (self.width, self.height) != (w, h) || self.bytes.len() != w * h * 3 {
            *self = Self::render_at_scale(sc, self.logical_height, scroll, self.requested_scale);
            return ScrollPaint::Full;
        }
        let off = scroll.clamp(0, (sc.height - self.logical_height).max(0));
        let shift = (f64::from(off) - f64::from(self.logical_scroll)) * self.scale.0;
        if shift == 0. && !self.overlay {
            return ScrollPaint::Unchanged;
        }
        self.logical_scroll = off;
        if self.overlay || shift.fract() != 0. || shift.abs() >= self.height as f64 {
            self.overlay = false;
            self.paint_region(sc, 0, self.height, true);
            return ScrollPaint::Full;
        }
        let rows = shift.abs() as usize;
        let stride = self.width * 3;
        let start = rows * stride;
        if shift > 0. {
            self.bytes.copy_within(start.., 0);
            self.paint_region(sc, self.height - rows, self.height, true);
        } else {
            let end = (self.height - rows) * stride;
            self.bytes.copy_within(..end, start);
            self.paint_region(sc, 0, rows, true);
        }
        ScrollPaint::Reused {
            repainted_rows: rows,
        }
    }
    fn paint_region(&mut self, sc: &Scene, start: usize, end: usize, indexed: bool) {
        let guard = PaintGuard {
            canceled: None,
            pixels: None,
        };
        self.paint_region_guarded(sc, start, end, indexed, &guard)
            .expect("ordinary surface has no guard");
    }
    fn paint_region_guarded(
        &mut self,
        sc: &Scene,
        start: usize,
        end: usize,
        indexed: bool,
        guard: &PaintGuard<'_>,
    ) -> Result<(), PaintFailure> {
        guard.check()?;
        let w = self.width;
        let h = self.height;
        let bpr = w * 3;
        guard.charge(w * (end - start))?;
        self.bytes[start * bpr..end * bpr].fill(255);
        self.clip_y0 = start as i32;
        self.clip_y1 = end as i32;
        let scale = self.scale;
        let off = self.logical_scroll;
        let logical_height = self.logical_height;
        let band0 = off
            .saturating_add((start as f64 / scale.0).floor() as i32)
            .saturating_sub(2)
            .max(0);
        let band1 = off
            .saturating_add((end as f64 / scale.0).ceil() as i32)
            .saturating_add(2);
        if let Some(c) = sc.canvas {
            guard.charge(w * (end - start))?;
            self.rect(
                Rect {
                    x: 0,
                    y: 0,
                    w: w as i32,
                    h: h as i32,
                },
                c,
            );
        }
        let mut draw = |op: &Op| -> Result<(), PaintFailure> {
            guard.check()?;
            if guard.pixels.is_some() {
                let rect = match op {
                    Op::Rect(r, _)
                    | Op::Translucent(r, _, _)
                    | Op::Checkmark(r, _, _)
                    | Op::Image(r, _)
                    | Op::Frame { rect: r, .. }
                    | Op::Text { rect: r, .. } => *r,
                };
                guard.charge(visible_pixels(scale.rect(rect, off), w, start, end))?;
            }
            match op {
                Op::Rect(r, c) => self.rect(scale.rect(*r, off), *c),
                Op::Translucent(r, c, a) => self.rect_alpha(scale.rect(*r, off), *c, *a),
                Op::Frame {
                    rect,
                    fill,
                    fill_alpha,
                    stroke,
                    stroke_alpha,
                    thickness,
                    radius,
                } => {
                    self.frame(
                        scale.rect(*rect, off),
                        *fill,
                        *stroke,
                        scale.px(*thickness),
                        scale.px(*radius),
                        *fill_alpha,
                        *stroke_alpha,
                    );
                }
                Op::Checkmark(r, ink, alpha) => self.checkmark(scale.rect(*r, off), *ink, *alpha),
                Op::Image(r, img) => {
                    let r = scale.rect(*r, off);
                    for y in r.y.max(start as i32)..(r.y + r.h).min(end as i32) {
                        if y & 31 == 0 {
                            guard.check()?;
                        }
                        for x in r.x.max(0)..(r.x + r.w).min(w as i32) {
                            let pixel = ((y - r.y) as usize * img.height / r.h as usize)
                                * img.width
                                + (x - r.x) as usize * img.width / r.w as usize;
                            let src = &img.rgb[pixel * 3..pixel * 3 + 3];
                            let dst = ((y as usize) * w + x as usize) * 3;
                            let a = img.alpha.as_ref().map_or(255, |a| u32::from(a[pixel]));
                            if a == 255 {
                                self.bytes[dst..dst + 3].copy_from_slice(src);
                            } else if a != 0 {
                                for (k, &c) in src.iter().enumerate() {
                                    self.bytes[dst + k] = blend(c, self.bytes[dst + k], a);
                                }
                            }
                        }
                    }
                }
                Op::Text {
                    rect,
                    baseline,
                    text,
                    style,
                } => {
                    let logical_base = baseline - off;
                    if logical_base + style.font < 0 || logical_base - style.font > logical_height {
                        return Ok(());
                    }
                    let base = scale.px(logical_base);
                    let device_font = scale.px(style.font).max(1);
                    let face = style.typeface();
                    if face.shaped(text) {
                        let logical_clusters = face != font::Typeface::DEFAULT;
                        let shape_font = if logical_clusters {
                            style.font
                        } else {
                            device_font
                        };
                        let run = font_fallback::shape(text, shape_font, face);
                        for (i, placed) in run.glyphs.into_iter().enumerate() {
                            if i & 127 == 0 {
                                guard.check()?;
                            }
                            let x = if logical_clusters {
                                scale.px(rect.x + placed.x)
                            } else {
                                scale.px(rect.x) + placed.x
                            };
                            let y = if logical_clusters {
                                scale.px(logical_base - placed.y)
                            } else {
                                base - placed.y
                            };
                            self.paint_glyph(
                                placed.glyph,
                                x,
                                y,
                                device_font,
                                style.color,
                                style.ink_alpha,
                            );
                        }
                    } else {
                        let mut x = rect.x;
                        for (i, c) in text.chars().enumerate() {
                            if i & 127 == 0 {
                                guard.check()?;
                            }
                            self.letter(
                                c,
                                scale.px(x),
                                base,
                                device_font,
                                style.color,
                                style.ink_alpha,
                            );
                            x += font::advance(c, style.font)
                        }
                    }
                    if style.underline {
                        self.rect_alpha(
                            scale.rect(
                                Rect {
                                    x: rect.x,
                                    y: baseline + 2,
                                    w: rect.w,
                                    h: (style.font / 16).max(1),
                                },
                                off,
                            ),
                            style.color,
                            style.ink_alpha,
                        )
                    }
                }
            }
            Ok(())
        };
        if let Some(bands) = sc.bands.as_ref().filter(|_| indexed) {
            for index in bands.visible(band0, band1.saturating_sub(band0)) {
                draw(&sc.ops[index])?;
            }
        } else {
            for op in &sc.ops {
                draw(op)?;
            }
        }
        self.clip_y0 = 0;
        self.clip_y1 = h as i32;
        Ok(())
    }
    /// Highlight find results from Scene::find at the current device scale.
    pub fn highlight(&mut self, matches: &[crate::TextMatch], document_height: i32, scroll: i32) {
        self.tint(
            matches.iter().flat_map(|m| &m.bounds),
            document_height,
            scroll,
            [214, 80, 121],
            58,
        );
    }
    /// Paint a selection overlay without changing layout or clipboard text.
    pub fn mark_selection(
        &mut self,
        selection: &crate::TextSelection,
        document_height: i32,
        scroll: i32,
    ) {
        self.tint(
            &selection.bounds,
            document_height,
            scroll,
            [91, 150, 229],
            85,
        );
    }
    fn tint<'a>(
        &mut self,
        regions: impl IntoIterator<Item = &'a Rect>,
        document_height: i32,
        scroll: i32,
        color: [u8; 3],
        alpha: u32,
    ) {
        self.overlay = true;
        let at = scroll.clamp(0, (document_height - self.logical_height).max(0));
        for logical in regions {
            let r = self.scale.rect(*logical, at);
            for y in r.y.max(self.clip_y0)..(r.y + r.h).min(self.clip_y1) {
                for x in r.x.max(0)..(r.x + r.w).min(self.width as i32) {
                    let i = 3 * (y as usize * self.width + x as usize);
                    for (k, c) in color.into_iter().enumerate() {
                        self.bytes[i + k] = blend(c, self.bytes[i + k], alpha);
                    }
                }
            }
        }
    }
    /// Paint the union of two round-ended strokes in local device pixels.
    /// Coverage is computed once at the elbow (no double-darkening), before the
    /// control's disabled opacity is applied. Clipping is shared with scroll bands.
    fn checkmark(&mut self, r: Rect, ink: Color, alpha: u8) {
        let d = r.w.min(r.h) as f32;
        if d < 1. || alpha == 0 {
            return;
        }
        let offset = ((r.w as f32 - d) * 0.5, (r.h as f32 - d) * 0.5);
        let point = |x: f32, y: f32| (offset.0 + x * d, offset.1 + y * d);
        let a = point(0.225, 0.515);
        let b = point(0.425, 0.705);
        let c = point(0.785, 0.310);
        let radius = (d * 0.058).max(0.58);
        let distance = |x: f32, y: f32, p: (f32, f32), q: (f32, f32)| {
            let (vx, vy) = (q.0 - p.0, q.1 - p.1);
            let u = (((x - p.0) * vx + (y - p.1) * vy) / (vx * vx + vy * vy)).clamp(0., 1.);
            ((x - p.0 - u * vx).powi(2) + (y - p.1 - u * vy).powi(2)).sqrt()
        };
        for y in r.y.max(self.clip_y0)..r.y.saturating_add(r.h).min(self.clip_y1) {
            for x in r.x.max(0)..r.x.saturating_add(r.w).min(self.width as i32) {
                let (px, py) = ((x - r.x) as f32 + 0.5, (y - r.y) as f32 + 0.5);
                let dist = distance(px, py, a, b).min(distance(px, py, b, c));
                let cover = ((radius + 0.5 - dist).clamp(0., 1.) * 255.).round() as u32;
                if cover == 0 {
                    continue;
                }
                let op = opacity(cover, alpha);
                let at = (y as usize * self.width + x as usize) * 3;
                for (i, c) in [ink.0, ink.1, ink.2].into_iter().enumerate() {
                    self.bytes[at + i] = blend(c, self.bytes[at + i], op);
                }
            }
        }
    }
    fn frame(
        &mut self,
        rect: Rect,
        fill: Option<Color>,
        stroke: Option<Color>,
        thickness: i32,
        radius: i32,
        fill_alpha: u8,
        stroke_alpha: u8,
    ) {
        let half = (rect.w.min(rect.h) / 2).max(0);
        let r = radius.clamp(0, half);
        let b = stroke.map_or(0, |_| thickness.clamp(0, half));
        let x0 = rect.x.max(0);
        let x1 = rect.x.saturating_add(rect.w).min(self.width as i32);
        let y0 = rect.y.max(self.clip_y0);
        let y1 = rect.y.saturating_add(rect.h).min(self.clip_y1);
        if x0 >= x1 || y0 >= y1 || (fill.is_none() && b == 0) {
            return;
        }
        let rgb = |v: Color| [v.0, v.1, v.2];
        let f = fill.map(rgb);
        let s = stroke.map(rgb);
        let k = r.max(b);
        let cx = |x: i32| x.clamp(x0, x1);
        let (xl, xr) = (cx(rect.x + k), cx(rect.x + rect.w - k));
        for y in y0..y1 {
            let dy = y - rect.y;
            let row = y as usize * self.width * 3;
            if k <= dy && dy < rect.h - k {
                // Both coverage masks are solid rectangles on this scanline.
                if b > 0 {
                    // Background lies under the border. Opaque borders can
                    // skip writing the two covered spans.
                    if stroke_alpha < 255 {
                        self.span_alpha(row, x0, x1, f, fill_alpha);
                    } else {
                        self.span_alpha(
                            row,
                            cx(rect.x + b),
                            cx(rect.x + rect.w - b),
                            f,
                            fill_alpha,
                        );
                    }
                    self.span_alpha(row, x0, cx(rect.x + b), s, stroke_alpha);
                    self.span_alpha(row, cx(rect.x + rect.w - b), x1, s, stroke_alpha);
                } else {
                    self.span_alpha(row, x0, x1, f, fill_alpha);
                }
                continue;
            }
            // Only the two corner pieces need supersample coverage math.
            let inside = b <= dy && dy < rect.h - b;
            if inside || stroke_alpha < 255 {
                self.span_alpha(row, xl, xr, f, fill_alpha);
            }
            if !inside {
                self.span_alpha(row, xl, xr, s, stroke_alpha);
            }
            for x in (x0..xl).chain(xr..x1) {
                let dx = x - rect.x;
                let outer = coverage(dx, dy, rect.w, rect.h, r);
                if outer == 0 {
                    continue;
                }
                let inner = if b > 0 {
                    coverage(
                        dx - b,
                        dy - b,
                        rect.w - 2 * b,
                        rect.h - 2 * b,
                        (r - b).max(0),
                    )
                    .min(outer)
                } else {
                    outer
                };
                let sa = s.map_or(0, |_| opacity(outer - inner, stroke_alpha));
                let fa = f.map_or(0, |_| opacity(outer - sa, fill_alpha));
                let at = row + x as usize * 3;
                let fill = f.unwrap_or([0; 3]);
                let stroke = s.unwrap_or([0; 3]);
                for i in 0..3 {
                    self.bytes[at + i] = ((fa * u32::from(fill[i])
                        + sa * u32::from(stroke[i])
                        + (255 - fa - sa) * u32::from(self.bytes[at + i])
                        + 127)
                        / 255) as u8;
                }
            }
        }
    }
    fn span(&mut self, row: usize, left: i32, right: i32, color: Option<[u8; 3]>) {
        if let Some(color) = color.filter(|_| left < right) {
            for px in
                self.bytes[row + left as usize * 3..row + right as usize * 3].chunks_exact_mut(3)
            {
                px.copy_from_slice(&color);
            }
        }
    }
    fn span_alpha(&mut self, row: usize, left: i32, right: i32, color: Option<[u8; 3]>, alpha: u8) {
        if alpha == 255 {
            self.span(row, left, right, color);
        } else if let Some(color) = color.filter(|_| left < right && alpha > 0) {
            for px in
                self.bytes[row + left as usize * 3..row + right as usize * 3].chunks_exact_mut(3)
            {
                for (k, c) in color.into_iter().enumerate() {
                    px[k] = blend(c, px[k], u32::from(alpha));
                }
            }
        }
    }
    fn rect_alpha(&mut self, r: Rect, c: Color, alpha: u8) {
        if alpha == 255 {
            self.rect(r, c);
        } else if alpha != 0 {
            let x0 = r.x.max(0);
            let x1 = r.x.saturating_add(r.w).min(self.width as i32);
            for y in r.y.max(self.clip_y0)..r.y.saturating_add(r.h).min(self.clip_y1) {
                self.span_alpha(
                    y as usize * self.width * 3,
                    x0,
                    x1,
                    Some([c.0, c.1, c.2]),
                    alpha,
                );
            }
        }
    }
    #[cfg(test)]
    fn frame_reference(
        &mut self,
        rect: Rect,
        fill: Option<Color>,
        stroke: Option<Color>,
        thickness: i32,
        radius: i32,
    ) {
        let max_radius = rect.w.min(rect.h) / 2;
        let r = radius.clamp(0, max_radius.max(0));
        let b = if stroke.is_some() {
            thickness.clamp(0, max_radius.max(0))
        } else {
            0
        };
        for y in rect.y.max(0)..(rect.y + rect.h).min(self.clip_y1) {
            for x in rect.x.max(0)..(rect.x + rect.w).min(self.width as i32) {
                let dx = x - rect.x;
                let dy = y - rect.y;
                let a = coverage(dx, dy, rect.w, rect.h, r);
                if a == 0 {
                    continue;
                }
                let inner = if b > 0 {
                    coverage(
                        dx - b,
                        dy - b,
                        rect.w - 2 * b,
                        rect.h - 2 * b,
                        (r - b).max(0),
                    )
                    .min(a)
                } else {
                    a
                };
                let c = fill.map_or(0, |_| inner);
                let d = stroke.map_or(0, |_| a - inner);
                let f = fill.map(|v| [v.0, v.1, v.2]).unwrap_or([0; 3]);
                let s = stroke.map(|v| [v.0, v.1, v.2]).unwrap_or([0; 3]);
                let off = (y as usize * self.width + x as usize) * 3;
                for k in 0..3 {
                    self.bytes[off + k] = ((c * u32::from(f[k])
                        + d * u32::from(s[k])
                        + (255 - c - d) * u32::from(self.bytes[off + k])
                        + 127)
                        / 255) as u8;
                }
            }
        }
    }
    fn rect(&mut self, r: Rect, c: Color) {
        let x0 = r.x.max(0);
        let x1 = r.x.saturating_add(r.w).min(self.width as i32);
        let y0 = r.y.max(self.clip_y0);
        let y1 = r.y.saturating_add(r.h).min(self.clip_y1);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let stride = self.width * 3;
        let row = y0 as usize * stride;
        self.span(row, x0, x1, Some([c.0, c.1, c.2]));
        let first = row + x0 as usize * 3;
        let limit = row + x1 as usize * 3;
        for y in y0 + 1..y1 {
            let next = y as usize * stride + x0 as usize * 3;
            self.bytes.copy_within(first..limit, next);
        }
    }
    fn paint_glyph(
        &mut self,
        id: font_fallback::Glyph,
        x: i32,
        baseline: i32,
        size: i32,
        ink: Color,
        alpha: u8,
    ) {
        let bitmap = font_fallback::bitmap(id, size);
        let m = bitmap.metrics;
        let left = x + m.xmin;
        let top = baseline - m.ymin - m.height as i32;
        for dy in top.max(self.clip_y0)..(top + m.height as i32).min(self.clip_y1) {
            for dx in left.max(0)..(left + m.width as i32).min(self.width as i32) {
                let a = opacity(
                    u32::from(bitmap.mask[(dy - top) as usize * m.width + (dx - left) as usize]),
                    alpha,
                );
                if a == 0 {
                    continue;
                }
                let i = (dy as usize * self.width + dx as usize) * 3;
                for (k, c) in [ink.0, ink.1, ink.2].iter().copied().enumerate() {
                    self.bytes[i + k] = blend(c, self.bytes[i + k], a);
                }
            }
        }
    }
    fn letter(&mut self, ch: char, x: i32, base: i32, size: i32, color: Color, alpha: u8) {
        let g = font::glyph(ch);
        if g.w == 0 || g.h == 0 {
            return;
        }
        let scale = size as f32 / 48.0;
        // Position relative to the integer origin. Adding the screen-space
        // origin before the subpixel calculation can round edge coverage
        // differently after an exact integer row translation.
        let left = g.left as f32 * scale;
        let top = g.top as f32 * scale;
        let x0 = x + left.floor() as i32;
        let x1 = x + (left + g.w as f32 * scale).ceil() as i32;
        let y0 = base + top.floor() as i32;
        let y1 = base + (top + g.h as f32 * scale).ceil() as i32;
        for dy in y0.max(self.clip_y0)..y1.min(self.clip_y1) {
            for dx in x0.max(0)..x1.min(self.width as i32) {
                let gx = ((dx - x) as f32 + 0.5 - left) / scale - 0.5;
                let gy = ((dy - base) as f32 + 0.5 - top) / scale - 0.5;
                let (ix, iy) = (gx.floor() as i32, gy.floor() as i32);
                let (tx, ty) = (gx - ix as f32, gy - iy as f32);
                let sample = |i: i32, j: i32| {
                    if i < 0 || j < 0 || i >= g.w as i32 || j >= g.h as i32 {
                        0.0
                    } else {
                        g.mask[j as usize * g.w + i as usize] as f32
                    }
                };
                let a = ((sample(ix, iy) * (1. - tx) + sample(ix + 1, iy) * tx) * (1. - ty)
                    + (sample(ix, iy + 1) * (1. - tx) + sample(ix + 1, iy + 1) * tx) * ty)
                    .round() as u32;
                let a = opacity(a, alpha);
                let off = (dy as usize * self.width + dx as usize) * 3;
                for (k, c) in [color.0, color.1, color.2].iter().enumerate() {
                    self.bytes[off + k] =
                        ((u32::from(*c) * a + u32::from(self.bytes[off + k]) * (255 - a) + 127)
                            / 255) as u8
                }
            }
        }
    }
    pub fn ppm(&self) -> Vec<u8> {
        let mut out = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        out.extend_from_slice(&self.bytes);
        out
    }
    pub fn png(&self) -> Vec<u8> {
        use std::sync::OnceLock;
        static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
        let tab = TABLE.get_or_init(|| {
            let mut table = [0; 256];
            for (n, slot) in table.iter_mut().enumerate() {
                let mut v = n as u32;
                for _ in 0..8 {
                    v = if v & 1 == 1 {
                        (v >> 1) ^ 0xedb88320
                    } else {
                        v >> 1
                    }
                }
                *slot = v
            }
            table
        });
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |tag: &[u8; 4], d: &[u8]| {
            let mut crc = !0u32;
            out.extend_from_slice(&(d.len() as u32).to_be_bytes());
            out.extend_from_slice(tag);
            out.extend_from_slice(d);
            for b in tag.iter().chain(d) {
                crc = (crc >> 8) ^ tab[((crc as u8) ^ b) as usize]
            }
            out.extend_from_slice(&(!crc).to_be_bytes());
        };
        let mut hdr = (self.width as u32).to_be_bytes().to_vec();
        hdr.extend((self.height as u32).to_be_bytes());
        hdr.extend([8, 2, 0, 0, 0]);
        chunk(b"IHDR", &hdr);
        let mut pixels = Vec::with_capacity(self.bytes.len() + self.height);
        for row in self.bytes.chunks(self.width * 3) {
            pixels.push(0);
            pixels.extend_from_slice(row)
        }
        let (mut a, mut b) = (1u32, 0u32);
        let mut z = vec![0x78, 0x01];
        let mut it = pixels.chunks(65535).peekable();
        while let Some(v) = it.next() {
            z.push(it.peek().is_none() as u8);
            let n = v.len() as u16;
            z.extend(n.to_le_bytes());
            z.extend((!n).to_le_bytes());
            z.extend_from_slice(v);
            for &p in v {
                a = (a + u32::from(p)) % 65521;
                b = (b + a) % 65521
            }
        }
        z.extend(((b << 16) | a).to_be_bytes());
        chunk(b"IDAT", &z);
        chunk(b"IEND", &[]);
        out
    }
}

#[cfg(test)]
mod culling_tests {
    use super::*;
    use crate::{dom::Document, layout::layout};
    use std::path::Path;
    #[test]
    fn fast_frame_paths_are_byte_exact_on_color_stroke_and_clipping() {
        let mut state = 0x1343153a_u32;
        let mut next = |limit: u32| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) % limit
        };
        let sc = layout(
            &Document::parse("<p></p>").unwrap(),
            72,
            Path::new("."),
            Path::new("index.html"),
        );
        for i in 0..440 {
            let r = Rect {
                x: next(104) as i32 - 40,
                y: next(102) as i32 - 38,
                w: next(87) as i32,
                h: next(91) as i32,
            };
            let radius = next(54) as i32;
            let stroke = next(30) as i32;
            let a = (i % 3 != 0).then_some(Color(30, 120, 14));
            let b = (i % 5 != 0).then_some(Color(232, 31, 97));
            let mut reference = Surface::render(&sc, 69, 0);
            let mut fast = Surface::render(&sc, 69, 0);
            reference.rect(
                Rect {
                    x: 0,
                    y: 0,
                    w: 72,
                    h: 69,
                },
                Color(16, 43, 210),
            );
            fast.rect(
                Rect {
                    x: 0,
                    y: 0,
                    w: 72,
                    h: 69,
                },
                Color(16, 43, 210),
            );
            reference.frame_reference(r, a, b, stroke, radius);
            fast.frame(r, a, b, stroke, radius, 255, 255);
            assert_eq!(
                fast.bytes, reference.bytes,
                "row {i}, {r:?}, r={radius}, b={stroke}"
            );
        }
    }
    #[test]
    fn scrolling_an_indexed_document_does_not_change_any_pixels() {
        let chunks=(0..440).map(|i|format!("<section class='card'><p>Local record {i}</p><p><a href='index.html'>Read detail</a></p></section>")).collect::<String>();
        let doc=Document::parse(&format!("<style>body{{background:#eee}}.card{{border-radius:8px;border:1px solid #222;background:#ecc}}p{{margin:2px}}</style>{chunks}")).unwrap();
        let scene = layout(
            &doc,
            440,
            Path::new("fixtures"),
            Path::new("fixtures/index.html"),
        );
        assert!(scene.height > 20000);
        assert!(scene.bands.as_ref().unwrap().visible(768, 392).len() * 8 < scene.ops.len());
        for off in [0, 255, 256, 257, 1000, 7999, i32::MAX] {
            assert_eq!(
                Surface::render_mode(&scene, 392, off, 1., true).bytes,
                Surface::render_mode(&scene, 392, off, 1., false).bytes,
                "scroll={off}"
            );
        }
    }
}
