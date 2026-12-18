//! Native new-tab content and customization. Document pages never access these preferences.
use crate::{
    clockface,
    profile::{Face, Settings, TimeFormat},
    rows,
    wallpaper::{self, Picture},
    App, FaceTile,
};
use chrono::{Local, Timelike};
use slint::{ComponentHandle, Timer};
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::mpsc, time::Duration};

pub struct ArtState {
    pub picture: Picture,
    pub generation: u64,
    uploaded: u64,
    stamp: Option<(
        i32,
        i32,
        u32,
        u32,
        u32,
        u64,
        bool,
        Face,
        TimeFormat,
        i32,
        i32,
    )>,
    tiles: Option<(Face, i32, i32, u32)>,
    system_twelve: bool,
    pub(crate) audit_time: Option<(u32, u32)>,
}
impl ArtState {
    pub fn new() -> Self {
        Self {
            picture: Picture::builtin(),
            generation: 0,
            uploaded: u64::MAX,
            stamp: None,
            tiles: None,
            system_twelve: clockface::system_twelve(),
            audit_time: None,
        }
    }
}
impl App {
    pub fn new_tab_art(&mut self) {
        let Some(u) = self.ui.upgrade() else { return };
        if self.art.uploaded != self.art.generation {
            u.set_wallpaper(self.art.picture.slint());
            self.art.uploaded = self.art.generation;
        }
        let dpi = u.window().scale_factor().clamp(0.75, 4.);
        let format = match self.settings.time_format {
            TimeFormat::System => 0,
            TimeFormat::Twelve => 1,
            TimeFormat::TwentyFour => 2,
        };
        u.set_time_format(format);
        u.set_weight(self.settings.weight);
        u.set_width_axis(self.settings.width);
        let (weight, width) = clockface::axis(self.settings.face);
        u.set_has_weight(weight);
        u.set_has_width(width);
        u.set_editorial(self.settings.face == Face::Editorial);
        u.set_minimum_weight(if self.settings.face == Face::Handwritten {
            400
        } else {
            300
        });
        u.set_custom_photo(self.settings.photo_name.is_some());
        u.set_photo_name(
            self.settings
                .photo_name
                .as_deref()
                .unwrap_or("West Wall")
                .into(),
        );
        if self.panel == "settings" {
            let key = (
                self.settings.face,
                self.settings.weight,
                self.settings.width,
                (dpi * 128.).round() as u32,
            );
            if self.art.tiles != Some(key) {
                let mut tiles = vec![];
                for (id, face) in Face::ALL.into_iter().enumerate() {
                    let opts = Settings {
                        face,
                        ..self.settings.clone()
                    };
                    let selected = face == self.settings.face;
                    tiles.push(FaceTile {
                        id: id as i32,
                        name: face.label().into(),
                        preview: clockface::render(&opts, "23:42", None, 34. * dpi)
                            .ink([237, 230, 234]),
                        selected,
                    });
                }
                u.set_faces(rows(tiles));
                self.art.tiles = Some(key);
            }
        }
        if self.view.is_some() {
            return;
        }
        let (w, h) = (
            u.get_viewport_width().clamp(1., 8192.),
            u.get_viewport_height().clamp(1., 8192.),
        );
        if w < 16. || h < 16. {
            return;
        }
        let now = Local::now();
        let (hh, mm) = self.art.audit_time.unwrap_or((now.hour(), now.minute()));
        let k = (
            w.round() as i32,
            h.round() as i32,
            hh,
            mm,
            (dpi * 128.).round() as u32,
            self.art.generation,
            self.classic,
            self.settings.face,
            self.settings.time_format,
            self.settings.weight,
            self.settings.width,
        );
        if self.art.stamp == Some(k) {
            return;
        }
        self.art.stamp = Some(k);
        let stamp = clockface::stamp(hh, mm, self.settings.time_format, self.art.system_twelve);
        let ink_size = (0.152 * h).min(104.).min(w * 0.215).max(22.);
        let mut mask =
            clockface::render(&self.settings, &stamp.digits, stamp.period, ink_size * dpi);
        let max_width = (w - 32.).max(20.) * dpi;
        if mask.w as f32 > max_width {
            mask = clockface::render(
                &self.settings,
                &stamp.digits,
                stamp.period,
                ink_size * dpi * (max_width / mask.w as f32),
            );
        }
        let (mw, mh) = (mask.w as f32 / dpi, mask.h as f32 / dpi);
        let (bw, top, bottom) = if self.classic {
            (
                286f32.min((w - 50.).max(16.)),
                h * 0.36 - 54.,
                h * 0.36 + 8.,
            )
        } else {
            (
                mw.max(286f32.min(w - 8.)),
                h * 0.49 - mh + 7.,
                h * 0.49 + 55.,
            )
        };
        let plan = wallpaper::contrast(
            &self.art.picture,
            (w, h),
            ((w - bw) / 2., top, (w + bw) / 2., bottom),
        );
        let (padding, scaled_width, scaled_height) = (
            16.,
            (bw + 32.).ceil() as usize,
            (bottom - top + 32.).ceil() as usize,
        );
        u.set_scrim(if plan.alpha > 0 {
            wallpaper::scrim(plan, scaled_width, scaled_height)
        } else {
            slint::Image::default()
        });
        u.set_scrim_width(scaled_width as f32);
        u.set_scrim_height(scaled_height as f32);
        u.set_scrim_top(top - padding);
        u.set_text_ink(slint::Color::from_rgb_u8(
            plan.ink[0],
            plan.ink[1],
            plan.ink[2],
        ));
        u.set_light_ink(plan.light());
        u.set_clock_image(mask.ink(plan.ink));
        u.set_clock_width(mw);
        u.set_clock_height(mh);
        u.set_clock_text(
            format!(
                "{}{}",
                stamp.digits,
                stamp.period.map(|p| format!(" {p}")).unwrap_or_default()
            )
            .into(),
        );
        u.set_greeting(stamp.greeting.into());
    }
    pub fn font_axis(&mut self, key: &str, v: f32) {
        if !v.is_finite() {
            return;
        }
        let (w, wd) = clockface::axis(self.settings.face);
        match key {
            "weight" if w || self.settings.face == Face::Editorial => {
                self.settings.weight = (v.round() as i32).clamp(
                    if self.settings.face == Face::Handwritten {
                        400
                    } else {
                        300
                    },
                    700,
                )
            }
            "width" if wd => self.settings.width = (v.round() as i32).clamp(75, 125),
            _ => return,
        }
        self.new_tab_art();
    }
    pub fn reset_photo(&mut self) -> Result<(), String> {
        self.request = self.request.wrapping_add(1);
        if let Some(p) = &self.profile {
            match std::fs::remove_file(p.photo()) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("Could not reset the profile photo: {e}")),
            }
        }
        self.settings.photo_name = None;
        self.art.picture = Picture::builtin();
        self.art.generation = self.art.generation.wrapping_add(1);
        Ok(())
    }
}
// Decode in a worker. Keep the text editor active, and discard stale completions after Reset or a
// newer selection. Only RGB data and a sanitized filename can become part of the shell profile.
type PhotoReply = Result<(Picture, Option<Vec<u8>>), String>;
fn complete(a: &Rc<RefCell<App>>, request: u64, result: PhotoReply, from_cache: bool) {
    let mut b = a.borrow_mut();
    if b.request != request {
        return;
    }
    match result {
        Ok((pic, encoded)) => {
            if let (Some(p), Some(data)) = (&b.profile, encoded.as_deref()) {
                if let Err(e) = p
                    .ensure()
                    .and_then(|_| crate::profile::atomic(&p.photo(), data))
                {
                    b.notice = format!("Could not save your wallpaper: {e}");
                    b.sync_views(false);
                    return;
                }
            }
            if !from_cache {
                b.settings.photo_name = Some(pic.name.clone());
            }
            b.art.picture = pic;
            b.art.generation = b.art.generation.wrapping_add(1);
            if !from_cache {
                b.save();
            }
        }
        Err(msg) => {
            b.notice = if from_cache {
                format!("Saved wallpaper unavailable. {msg}")
            } else {
                msg
            };
        }
    }
    b.new_tab_art();
    if let Some(u) = b.ui.upgrade() {
        u.set_notice(b.notice.as_str().into());
    }
}
fn await_photo(
    a: std::rc::Weak<RefCell<App>>,
    id: u64,
    rx: mpsc::Receiver<PhotoReply>,
    cache: bool,
) {
    Timer::single_shot(Duration::from_millis(18), move || {
        let Some(app) = a.upgrade() else {
            return;
        };
        if app.borrow().request != id {
            return;
        }
        match rx.try_recv() {
            Ok(reply) => complete(&app, id, reply, cache),
            Err(mpsc::TryRecvError::Empty) => await_photo(Rc::downgrade(&app), id, rx, cache),
            Err(mpsc::TryRecvError::Disconnected) => complete(
                &app,
                id,
                Err("Photo loading was interrupted.".into()),
                cache,
            ),
        }
    });
}
pub fn load_photo(a: &Rc<RefCell<App>>, path: PathBuf, cache: bool) {
    let id = {
        let mut b = a.borrow_mut();
        b.request = b.request.wrapping_add(1);
        b.request
    };
    let (tx, rx) = mpsc::channel();
    let result = std::thread::Builder::new()
        .name("katakage-photo".into())
        .spawn(move || {
            let r = Picture::from_path(&path).and_then(|p| {
                let data = if cache { None } else { Some(p.jpeg()?) };
                Ok((p, data))
            });
            let _ = tx.send(r);
        });
    if result.is_err() {
        complete(a, id, Err("Photo worker could not start.".into()), cache);
        return;
    }
    await_photo(Rc::downgrade(a), id, rx, cache)
}
pub fn choose_photo(a: &Rc<RefCell<App>>) {
    let weak = Rc::downgrade(a);
    let r = slint::spawn_local(async move {
        let f = rfd::AsyncFileDialog::new()
            .set_title("Choose a local wallpaper")
            .add_filter("Photos", &["png", "jpg", "jpeg"])
            .pick_file()
            .await;
        if let (Some(a), Some(file)) = (weak.upgrade(), f) {
            load_photo(&a, file.path().to_path_buf(), false);
        }
    });
    if r.is_err() {
        let mut b = a.borrow_mut();
        b.notice = "This desktop does not provide a file picker.".into();
        b.sync_views(false);
    }
}
/// One wake per minute, aligned to wall time. Typing in the address bar is not disturbed.
pub fn start_clock(a: &Rc<RefCell<App>>) {
    let n = Local::now();
    let wait = Duration::from_millis(
        u64::from(60 - n.second()) * 1000 - u64::from(n.nanosecond() / 1_000_000) + 10,
    );
    let weak = Rc::downgrade(a);
    Timer::single_shot(wait, move || {
        if let Some(a) = weak.upgrade() {
            if a.borrow().view.is_none() {
                a.borrow_mut().new_tab_art();
            }
            start_clock(&a);
        }
    });
}
