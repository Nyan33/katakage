//! First document layout and, for bounded viewports, first paint outside the UI
//! thread. This receives verified, in-memory articles and no filesystem access.
use super::{
    lab_transport::{Article, Error, Failure},
    App, ShellWindow,
};
use katakage::{
    layout::Scene,
    paint::{PaintFailure, Surface},
    view::View,
};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Target {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) scale: f32,
}
impl Target {
    pub(super) fn screen(app: &App, ui: &ShellWindow) -> Option<Self> {
        use slint::ComponentHandle;
        let width = ui.get_viewport_width();
        let height = ui.get_viewport_height();
        let scale = ui.window().scale_factor() * app.zoom_factor();
        if !width.is_finite()
            || !height.is_finite()
            || width < 8.
            || height < 8.
            || !scale.is_finite()
            || !(0.25..=8.).contains(&scale)
        {
            return None;
        }
        let g = app.geometry(ui);
        Some(Self {
            w: g.css_w,
            h: g.css_h,
            scale,
        })
    }
}
pub(super) struct Layout {
    pub(super) target: Target,
    pub(super) scene: Scene,
    pub(super) surface: Option<Surface>,
}
pub(super) struct Arrival {
    pub(super) article: Article,
    pub(super) view: View,
    pub(super) layout: Option<Layout>,
}
pub(super) fn prepare(
    article: Article,
    existing: Option<View>,
    target: Option<Target>,
    current: Option<(String, i32)>,
    canceled: &AtomicBool,
) -> Result<Arrival, Failure> {
    let fail = || Failure {
        reason: Error::Superseded,
        at: article.url.clone(),
    };
    if canceled.load(Ordering::Acquire) {
        return Err(fail());
    }
    let view = existing.unwrap_or_else(|| article.view());
    let layout = if let Some(t) = target {
        let scene = view
            .layout_while_current(t.w, t.h, t.scale, canceled)
            .map_err(|why| match why {
                katakage::layout::LayoutFailure::Superseded => fail(),
                katakage::layout::LayoutFailure::BudgetExceeded => Failure {
                    reason: Error::LayoutLimit,
                    at: article.url.clone(),
                },
            })?;
        if canceled.load(Ordering::Acquire) {
            return Err(fail());
        }
        let scroll = current
            .filter(|(address, _)| address == article.url.as_str())
            .map(|(_, y)| y)
            .or_else(|| view.projected().map(|p| p.offset()))
            .or_else(|| {
                article
                    .url
                    .fragment()
                    .and_then(super::lab_transport::decoded_fragment)
                    .and_then(|f| scene.anchor(&f))
            })
            .unwrap_or(0)
            .clamp(0, (scene.height - t.h).max(0));
        let surface = Surface::render_while_current(&scene, t.h, scroll, t.scale, canceled)
            .map_err(|why| match why {
                PaintFailure::Superseded => fail(),
                PaintFailure::BudgetExceeded => Failure {
                    reason: Error::PaintLimit,
                    at: article.url.clone(),
                },
            })?;
        Some(Layout {
            target: t,
            scene,
            surface: Some(surface),
        })
    } else {
        None
    };
    if canceled.load(Ordering::Acquire) {
        return Err(fail());
    }
    Ok(Arrival {
        article,
        view,
        layout,
    })
}
