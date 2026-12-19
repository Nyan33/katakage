//! The Linux renderer receives a bounded transport packet and emits only
//! validated dimensions, plain semantic metadata, and RGB pixels. No HTML,
//! CSS, compressed image, system handle, or filesystem path crosses back.
use super::{
    lab_ipc as wire,
    lab_transport::{Error, Origin, Packet, MAX_URL},
};
use katakage::{layout::Rect, paint::Surface};
use serde::{Deserialize, Serialize};
use std::io;
use url::Url;

const MAGIC: [u8; 4] = *b"RPF1";
const TEST_COMMAND_ID: u64 = 1;
const PIXEL_MAX: usize = 6_000_000;
const META_MAX: usize = 260_000;
const TEXT_MAX: usize = 16_384;
const LINK_MAX: usize = 192;
const HEAD_MAX: usize = 96;
const LABEL_MAX: usize = 1_024;
const PAGE_HEIGHT_MAX: i32 = 1_000_000;

pub(super) const RENDER_COMMAND_MAX: usize = wire::RECEIPT_CAP + 20;
pub(super) const RENDER_REPLY_MAX: usize = PIXEL_MAX * 3 + META_MAX + 32;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Spec {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) scale: f32,
    pub(super) scroll: i32,
}
impl Spec {
    pub(super) fn pixels(self) -> io::Result<(usize, usize)> {
        if !(8..=4096).contains(&self.width)
            || !(8..=4096).contains(&self.height)
            || !(0.25..=8.0).contains(&self.scale)
            || !(-1..=PAGE_HEIGHT_MAX).contains(&self.scroll)
        {
            return Err(wire::invalid());
        }
        let (w, h) = Surface::pixel_dimensions(self.width, self.height, self.scale);
        if w * h > PIXEL_MAX {
            return Err(wire::invalid());
        }
        Ok((w, h))
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HitRect {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
}
impl HitRect {
    pub(super) fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x
            && y >= self.y
            && x < self.x.saturating_add(self.w)
            && y < self.y.saturating_add(self.h)
    }
    pub(super) fn clip(r: Rect, spec: Spec, scroll: i32) -> Option<Self> {
        let x1 = r.x.clamp(0, spec.width);
        let y1 = r.y.saturating_sub(scroll).clamp(0, spec.height);
        let x2 = r.x.saturating_add(r.w).clamp(0, spec.width);
        let y2 =
            r.y.saturating_add(r.h)
                .saturating_sub(scroll)
                .clamp(0, spec.height);
        (x1 < x2 && y1 < y2).then_some(Self {
            x: x1,
            y: y1,
            w: x2 - x1,
            h: y2 - y1,
        })
    }
    fn valid(self, spec: Spec) -> bool {
        self.x >= 0
            && self.y >= 0
            && self.w > 0
            && self.h > 0
            && self.x.checked_add(self.w).is_some_and(|x| x <= spec.width)
            && self.y.checked_add(self.h).is_some_and(|y| y <= spec.height)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    pub(super) label: String,
    pub(super) address: String,
    pub(super) rect: HitRect,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Heading {
    pub(super) label: String,
    pub(super) level: u8,
    pub(super) rect: HitRect,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Meta {
    pub(super) title: String,
    pub(super) text: String,
    pub(super) page_height: i32,
    pub(super) active_scroll: i32,
    pub(super) links: Vec<Link>,
    pub(super) headings: Vec<Heading>,
    pub(super) image_ops: u16,
    pub(super) missing_assets: u16,
    pub(super) paint_peak_rss_bytes: Option<usize>,
}
pub(super) struct Frame {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) rgb: Vec<u8>,
    pub(super) meta: Meta,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Rejection {
    InvalidDocument = 1,
    LayoutLimit = 2,
    PaintLimit = 3,
}
impl Rejection {
    pub(super) fn error(self) -> Error {
        match self {
            Self::InvalidDocument => Error::Format,
            Self::LayoutLimit => Error::LayoutLimit,
            Self::PaintLimit => Error::PaintLimit,
        }
    }
}

pub(super) fn plain(value: &str, max: usize) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        let ch = if nonvisual_control(ch) {
            if ch.is_whitespace() {
                ' '
            } else {
                continue;
            }
        } else {
            ch
        };
        if out.len() + ch.len_utf8() > max {
            break;
        }
        out.push(ch);
    }
    out
}
pub(super) fn label(value: &str) -> String {
    plain(value, LABEL_MAX)
}
pub(super) fn text(value: &str) -> String {
    plain(value, TEXT_MAX)
}

fn nonvisual_control(ch: char) -> bool {
    ch.is_control()
        || matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}
fn valid_text(value: &str, max: usize) -> bool {
    value.len() <= max && !value.chars().any(nonvisual_control)
}
fn valid(meta: &Meta, spec: Spec, origin: Origin) -> bool {
    let head = |h: &Heading| h.level > 0 && h.rect.valid(spec) && valid_text(&h.label, LABEL_MAX);
    let link = |l: &Link| {
        l.rect.valid(spec)
            && valid_text(&l.label, LABEL_MAX)
            && valid_text(&l.address, MAX_URL)
            && origin
                .typed(&l.address)
                .is_ok_and(|at| at.as_str() == l.address)
    };
    (1..=PAGE_HEIGHT_MAX).contains(&meta.page_height)
        && (0..=(meta.page_height - spec.height).max(0)).contains(&meta.active_scroll)
        && meta.links.len() <= LINK_MAX
        && meta.links.iter().all(link)
        && meta.headings.len() <= HEAD_MAX
        && meta.headings.iter().all(head)
        && meta
            .paint_peak_rss_bytes
            .is_none_or(|n| (1..=640 * 1024 * 1024).contains(&n))
        && valid_text(&meta.title, LABEL_MAX)
        && valid_text(&meta.text, TEXT_MAX)
}

pub(super) fn encode_command(spec: Spec, packet: Packet) -> io::Result<Vec<u8>> {
    spec.pixels()?;
    let encoded = wire::reply(TEST_COMMAND_ID, Ok(packet))?;
    let mut command = Vec::with_capacity(20 + encoded.len());
    command.extend_from_slice(&MAGIC);
    command.extend_from_slice(&spec.width.to_be_bytes());
    command.extend_from_slice(&spec.height.to_be_bytes());
    command.extend_from_slice(&spec.scale.to_bits().to_be_bytes());
    command.extend_from_slice(&spec.scroll.to_be_bytes());
    command.extend_from_slice(&encoded);
    Ok(command)
}
pub(super) fn decode_command(input: &[u8], origin: Origin) -> io::Result<(Spec, Packet)> {
    if input.len() < 21 || input[..4] != MAGIC {
        return Err(wire::invalid());
    }
    let number = |n: usize| input[n..n + 4].try_into().unwrap();
    let spec = Spec {
        width: i32::from_be_bytes(number(4)),
        height: i32::from_be_bytes(number(8)),
        scale: f32::from_bits(u32::from_be_bytes(number(12))),
        scroll: i32::from_be_bytes(number(16)),
    };
    spec.pixels()?;
    let packet = match wire::parse_reply(&input[20..], TEST_COMMAND_ID, origin)? {
        Some(Ok(packet)) => packet,
        _ => return Err(wire::invalid()),
    };
    Ok((spec, packet))
}
pub(super) fn encode_result(
    frame: Result<Frame, Rejection>,
    spec: Spec,
    origin: Origin,
) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(&MAGIC);
    match frame {
        Ok(frame) => {
            if !valid(&frame.meta, spec, origin)
                || (frame.width, frame.height) != spec.pixels()?
                || frame.rgb.len() != frame.width * frame.height * 3
            {
                return Err(wire::invalid());
            }
            let metadata = serde_json::to_vec(&frame.meta).map_err(|_| wire::invalid())?;
            if metadata.len() > META_MAX {
                return Err(wire::invalid());
            }
            out.reserve(9 + frame.rgb.len() + metadata.len());
            out.push(0);
            out.extend_from_slice(&(frame.width as u16).to_be_bytes());
            out.extend_from_slice(&(frame.height as u16).to_be_bytes());
            out.extend_from_slice(&(metadata.len() as u32).to_be_bytes());
            out.extend_from_slice(&metadata);
            out.extend_from_slice(&frame.rgb);
        }
        Err(rejection) => out.push(rejection as u8),
    }
    Ok(out)
}
pub(super) fn decode_result(
    mut input: Vec<u8>,
    spec: Spec,
    origin: Origin,
) -> io::Result<Result<Frame, Rejection>> {
    if input.len() < 5 || input[..4] != MAGIC {
        return Err(wire::invalid());
    }
    if input[4] != 0 {
        return match (input.len(), input[4]) {
            (5, 1) => Ok(Err(Rejection::InvalidDocument)),
            (5, 2) => Ok(Err(Rejection::LayoutLimit)),
            (5, 3) => Ok(Err(Rejection::PaintLimit)),
            _ => Err(wire::invalid()),
        };
    }
    if input.len() < 13 {
        return Err(wire::invalid());
    }
    let w = usize::from(u16::from_be_bytes(input[5..7].try_into().unwrap()));
    let h = usize::from(u16::from_be_bytes(input[7..9].try_into().unwrap()));
    let n = u32::from_be_bytes(input[9..13].try_into().unwrap()) as usize;
    if (w, h) != spec.pixels()? || n > META_MAX || input.len() != 13 + n + w * h * 3 {
        return Err(wire::invalid());
    }
    let meta = serde_json::from_slice(&input[13..13 + n]).map_err(|_| wire::invalid())?;
    if !valid(&meta, spec, origin) {
        return Err(wire::invalid());
    }
    // Move the existing allocation; no second retained copy of the large data.
    input.copy_within(13 + n.., 0);
    input.truncate(w * h * 3);
    Ok(Ok(Frame {
        width: w,
        height: h,
        rgb: input,
        meta,
    }))
}

pub(super) fn link_target(
    origin: Origin,
    article: &Url,
    base: &Url,
    reference: &str,
) -> Option<String> {
    let base = if reference.trim_matches(' ').starts_with('#') {
        article
    } else {
        base
    };
    origin.follow(base, reference).ok().map(|u| u.to_string())
}
