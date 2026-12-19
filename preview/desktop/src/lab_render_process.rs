//! Single-use Linux static renderer. It drops process rights before the first
//! input frame, accepts an immutable lab origin, and exits after one viewport.
use super::{
    lab_ipc as wire, lab_linux_sandbox as policy,
    lab_render_wire::{self as parcel, Frame, Heading, HitRect, Link, Meta, Rejection, Spec},
    lab_transport::{Error, Failure, Origin, Packet},
};
use katakage::{layout::Op, paint::Surface};
use std::{
    fs::File,
    io::{self, BufReader, BufWriter},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(8);
const POLL: Duration = Duration::from_millis(12);

pub(super) struct Receipt {
    pub(super) frame: Frame,
    pub(super) abi: u32,
}

fn stop(child: &mut Child) -> bool {
    if !matches!(child.try_wait(), Ok(Some(_))) {
        let _ = child.kill();
    }
    child.wait().is_ok()
}
pub(super) fn render(
    origin: Origin,
    packet: Packet,
    spec: Spec,
    canceled: &AtomicBool,
) -> Result<Receipt, Failure> {
    let at = packet.url.clone();
    let fail = |reason| Failure {
        reason,
        at: at.clone(),
    };
    let err = |_| fail(Error::WorkerUnavailable);
    if canceled.load(Ordering::Acquire) {
        return Err(fail(Error::Superseded));
    }
    let abi = policy::abi().map_err(err)?;
    let command = parcel::encode_command(spec, packet).map_err(|_| fail(Error::PaintLimit))?;
    let executable = std::env::current_exe().map_err(err)?;
    let mut launch = Command::new(&executable);
    if let Some(dir) = executable.parent() {
        launch.current_dir(dir);
    }
    let mut child = launch
        .arg("--https-isolated-renderer")
        .arg(origin.port().to_string())
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(err)?;
    let Some(stdin) = child.stdin.take() else {
        stop(&mut child);
        return Err(fail(Error::WorkerUnavailable));
    };
    let Some(stdout) = child.stdout.take() else {
        stop(&mut child);
        return Err(fail(Error::WorkerUnavailable));
    };
    let pid = child.id();
    let (tx, rx) = mpsc::sync_channel(1);
    let task = thread::Builder::new()
        .name("katakage-renderer-private-pipe".into())
        .spawn(move || {
            let transfer = || {
                let mut read = BufReader::new(stdout);
                let ready = wire::read_frame(&mut read, 32)?.ok_or_else(wire::invalid)?;
                wire::parse_ready(&ready, pid, abi)?;
                let mut write = BufWriter::new(stdin);
                wire::write_frame(&mut write, &command, parcel::RENDER_COMMAND_MAX)?;
                drop(write);
                let frame = wire::read_frame(&mut read, parcel::RENDER_REPLY_MAX)?
                    .ok_or_else(wire::invalid)?;
                // No partial or additional receipt is permitted.
                if wire::read_frame(&mut read, 32)?.is_some() {
                    return Err(wire::invalid());
                }
                parcel::decode_result(frame, spec, origin)
            };
            let _ = tx.send(transfer());
        });
    let task = match task {
        Ok(task) => task,
        Err(_) => {
            stop(&mut child);
            return Err(fail(Error::WorkerUnavailable));
        }
    };
    let deadline = Instant::now() + LIMIT;
    let result = loop {
        if canceled.load(Ordering::Acquire) {
            break Err(fail(Error::Superseded));
        }
        if Instant::now() >= deadline {
            break Err(fail(Error::WorkerUnavailable));
        }
        match rx.recv_timeout(POLL) {
            Ok(Ok(Ok(frame))) => break Ok(Receipt { frame, abi }),
            Ok(Ok(Err(rejection))) => break Err(fail(rejection.error())),
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
                break Err(fail(Error::WorkerUnavailable))
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    };
    let ordinary_exit = if result.is_ok() {
        loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if Instant::now() < deadline && !canceled.load(Ordering::Acquire) => {
                    thread::sleep(POLL)
                }
                _ => break false,
            }
        }
    } else {
        false
    };
    let reaped = stop(&mut child);
    // Drop the receiver first, so even a racing send cannot block the join.
    drop(rx);
    if task.join().is_err() || !reaped || (result.is_ok() && !ordinary_exit) {
        return Err(fail(Error::WorkerUnavailable));
    }
    if canceled.load(Ordering::Acquire) {
        return Err(fail(Error::Superseded));
    }
    result
}

pub(super) fn run_worker(port: u16) -> io::Result<()> {
    policy::close_extra_handles()?;
    let origin = Origin::new(port).map_err(|_| wire::invalid())?;
    let own_exe = std::env::current_exe()?;
    drop(File::open(&own_exe)?);
    let abi = policy::restrict_renderer_only()?;
    policy::require_denied(File::open(own_exe))?;
    let mut output = BufWriter::new(io::stdout().lock());
    wire::write_frame(&mut output, &wire::ready(std::process::id(), abi), 32)?;
    let mut input = BufReader::new(io::stdin().lock());
    let command =
        wire::read_frame(&mut input, parcel::RENDER_COMMAND_MAX)?.ok_or_else(wire::invalid)?;
    let (spec, packet) = parcel::decode_command(&command, origin)?;
    drop(command);
    if wire::read_frame(&mut input, 32)?.is_some() {
        return Err(wire::invalid());
    }
    let rendered = paint(spec, packet, origin);
    let frame = parcel::encode_result(rendered, spec, origin)?;
    wire::write_frame(&mut output, &frame, parcel::RENDER_REPLY_MAX)
}

pub(super) fn project_article(
    origin: Origin,
    packet: std::sync::Arc<Packet>,
    at: url::Url,
    viewport: super::lab_preparation::Target,
    scroll: Option<i32>,
    cancel: &AtomicBool,
) -> Result<super::lab_transport::Article, Failure> {
    use katakage::remote_projection::{
        ProjectedHeading, ProjectedLink, RemoteProjection, RemoteRaster, RemoteSemantics,
    };
    let fail = |reason| Failure {
        reason,
        at: at.clone(),
    };
    let mut candidate = (*packet).clone();
    let mut article_address = at.clone();
    article_address.set_fragment(None);
    let mut packet_address = candidate.url.clone();
    packet_address.set_fragment(None);
    if article_address != packet_address || origin.typed(at.as_str()).is_err() {
        return Err(fail(Error::DeniedOrigin));
    }
    candidate.url = at;
    let spec = Spec {
        width: viewport.w,
        height: viewport.h,
        scale: viewport.scale,
        scroll: scroll.unwrap_or(-1),
    };
    let packet = if candidate.url == packet.url {
        packet
    } else {
        std::sync::Arc::new(candidate)
    };
    let receipt = render(origin, (*packet).clone(), spec, cancel)?;
    let frame = receipt.frame;
    let rect = |r: HitRect| katakage::layout::Rect {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    };
    let missing_assets = usize::from(frame.meta.missing_assets);
    let paint_peak_rss_bytes = frame.meta.paint_peak_rss_bytes;
    let raster = RemoteRaster {
        css_width: spec.width,
        css_height: spec.height,
        scale: spec.scale,
        offset: frame.meta.active_scroll,
        page_height: frame.meta.page_height,
        width: frame.width,
        height: frame.height,
        rgb: frame.rgb,
    };
    let semantics = RemoteSemantics {
        title: frame.meta.title,
        text: frame.meta.text,
        links: frame
            .meta
            .links
            .into_iter()
            .map(|l| ProjectedLink {
                rect: rect(l.rect),
                label: l.label,
                destination: l.address,
            })
            .collect(),
        headings: frame
            .meta
            .headings
            .into_iter()
            .map(|h| ProjectedHeading {
                rect: rect(h.rect),
                label: h.label,
                level: h.level,
            })
            .collect(),
    };
    let projection = RemoteProjection::from_raster(raster, semantics).ok_or_else(|| Failure {
        at: packet.url.clone(),
        reason: Error::WorkerUnavailable,
    })?;
    Ok(super::lab_transport::Article::isolated(
        packet,
        projection,
        receipt.abi,
        missing_assets,
        paint_peak_rss_bytes,
    ))
}

pub(super) fn owned_verification(
    port: u16,
    ca: &std::path::Path,
    out: &std::path::Path,
) -> Result<(), String> {
    use super::lab_process::{TransportLifecycle, TransportProcess};
    use super::lab_transport::Partition;
    use std::{fs, io::Read, sync::Arc};

    if !ca.is_absolute() || out.exists() {
        return Err(
            "Supply an absolute owned CA and a fresh isolated-renderer output directory.".into(),
        );
    }
    let mut pem = Vec::new();
    File::open(ca)
        .and_then(|f| f.take((wire::CA_CAP + 1) as u64).read_to_end(&mut pem))
        .map_err(|e| e.to_string())?;
    if pem.is_empty() || pem.len() > wire::CA_CAP {
        return Err("Invalid owned test CA.".into());
    }
    let origin = Origin::new(port).map_err(|e| e.to_string())?;
    let transport = TransportProcess::spawn_brokered(origin, &pem)?;
    let mut fixture = TransportLifecycle::new(transport, Arc::from(pem));
    let partition = Partition {
        epoch: 1,
        container: 1,
    };
    let spec = Spec {
        width: 900,
        height: 620,
        scale: 1.25,
        scroll: -1,
    };
    let live = AtomicBool::new(false);
    let at = origin
        .typed(&format!("https://localhost:{port}/start"))
        .map_err(|e| e.to_string())?;
    let pkt = fixture
        .load_packet(at, partition, &live)
        .map_err(|e| e.reason.to_string())?;
    if pkt.url.path() != "/articles/katakage.html" {
        return Err("The isolated renderer did not receive the validated article redirect.".into());
    }
    let first = render(origin, pkt, spec, &live).map_err(|e| e.reason.to_string())?;
    let frame = &first.frame;
    let mint = frame
        .rgb
        .chunks_exact(3)
        .filter(|pixel| *pixel == [51, 173, 116])
        .count();
    if frame.meta.title != "Katakage Reading Lab"
        || !frame
            .meta
            .text
            .contains("Detailed coastline measurements on a synthetic test map.")
        || !frame
            .meta
            .headings
            .iter()
            .any(|h| h.label == "Reading Lab: Lunar Cartography")
        || mint < 700
        || frame.meta.image_ops == 0
    {
        return Err(
            "The isolated renderer did not produce the real text, heading and decoded image."
                .into(),
        );
    }
    let link = frame
        .meta
        .links
        .iter()
        .find(|l| l.label.contains("Read the second article"))
        .ok_or("The isolated renderer did not return this visible, same-origin link.")?;
    if !link.rect.contains(
        link.rect.x + (link.rect.w - 1) / 2,
        link.rect.y + (link.rect.h - 1) / 2,
    ) {
        return Err("Invalid owned link geometry.".into());
    }
    let addr = origin.typed(&link.address).map_err(|e| e.to_string())?;
    if addr.path() != "/articles/second.html" {
        return Err("The renderer did not return the approved relative destination.".into());
    }
    let pkt = fixture
        .load_packet(addr, partition, &live)
        .map_err(|e| e.reason.to_string())?;
    let next = render(origin, pkt, spec, &live).map_err(|e| e.reason.to_string())?;
    if next.frame.meta.title != "Second Lab Article"
        || !next
            .frame
            .meta
            .text
            .contains("Worked example for the second linked reading.")
    {
        return Err("The second linked fixture did not render inside the isolated process.".into());
    }
    if !fixture.stop() {
        return Err("The real transport service was not reaped.".into());
    }
    fs::create_dir(out).map_err(|e| e.to_string())?;
    for (name, f) in [
        ("isolated-first.png", frame),
        ("isolated-second.png", &next.frame),
    ] {
        image::save_buffer(
            out.join(name),
            &f.rgb,
            f.width as u32,
            f.height as u32,
            image::ColorType::Rgb8,
        )
        .map_err(|e| e.to_string())?;
    }
    let proof = serde_json::json!({
        "landlock_abi": first.abi,
        "distinct_renderer_process_exited_and_reaped": true,
        "transport_reaped": true,
        "raw_html_css_images_not_parsed_in_broker": true,
        "isolated_renderer_returned_only_rgb_and_fixed_metadata": true,
        "validated_https_article_redirect": true,
        "relative_link_opened_second_isolated_article": true,
        "first_frame_width": frame.width,
        "first_frame_height": frame.height,
        "first_frame_owned_image_pixels": mint,
        "entry": "isolated renderer integration driver, desktop address integration separate",
    });
    fs::write(out.join("isolated-renderer.json"), proof.to_string()).map_err(|e| e.to_string())?;
    println!("PASS isolated Linux renderer parsed controlled HTTPS articles and decoded an image through bounded private pipes.");
    Ok(())
}

// Process-self only, and the renderer is not granted usage data for any
// other process. Linux reports ru_maxrss in KiB. Sample before serializing
// pieces into the output pipe, so it is not a full IPC peak.
fn paint_peak_rss_bytes() -> Option<usize> {
    let mut store = std::mem::MaybeUninit::<libc::rusage>::uninit();
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, store.as_mut_ptr()) } != 0 {
        return None;
    }
    let kb = usize::try_from(unsafe { store.assume_init() }.ru_maxrss).ok()?;
    kb.checked_mul(1024)
}

fn paint(spec: Spec, packet: Packet, origin: Origin) -> Result<Frame, Rejection> {
    let article = packet
        .mount(origin)
        .map_err(|_| Rejection::InvalidDocument)?;
    let view = article.view();
    let live = AtomicBool::new(false);
    let scene = view
        .layout_while_current(spec.width, spec.height, spec.scale, &live)
        .map_err(|_| Rejection::LayoutLimit)?;
    let anchor_scroll = if spec.scroll < 0 {
        article
            .url
            .fragment()
            .and_then(super::lab_transport::decoded_fragment)
            .and_then(|f| scene.anchor(&f))
            .unwrap_or(0)
    } else {
        spec.scroll
    };
    let scroll = anchor_scroll.clamp(0, (scene.height - spec.height).max(0));
    let surface = Surface::render_while_current(&scene, spec.height, scroll, spec.scale, &live)
        .map_err(|_| Rejection::PaintLimit)?;
    let mut links = Vec::new();
    for item in scene.keyboard_links() {
        let Some(address) =
            parcel::link_target(origin, &article.url, &article.link_base, &item.href)
        else {
            continue;
        };
        let label = parcel::label(item.accessible_name.as_deref().unwrap_or(&address));
        for rect in &item.rects {
            if let Some(rect) = HitRect::clip(*rect, spec, scroll) {
                links.push(Link {
                    label: label.clone(),
                    address: address.clone(),
                    rect,
                });
                if links.len() >= 48 {
                    break;
                }
            }
        }
        if links.len() >= 48 {
            break;
        }
    }
    let headings = scene
        .outline()
        .iter()
        .filter_map(|h| {
            let rect = HitRect::clip(h.bounds, spec, scroll)?;
            Some(Heading {
                label: parcel::label(&h.name),
                level: h.level,
                rect,
            })
        })
        .take(48)
        .collect();
    let text = scene
        .select_all_text()
        .map(|s| parcel::text(&s.text))
        .unwrap_or_default();
    let image_ops = scene
        .ops()
        .iter()
        .filter(|op| matches!(op, Op::Image(..)))
        .count()
        .min(u16::MAX as usize) as u16;
    Ok(Frame {
        width: surface.width,
        height: surface.height,
        rgb: surface.bytes,
        meta: Meta {
            title: parcel::label(&view.page.title),
            text,
            page_height: scene.height.max(1),
            active_scroll: scroll,
            links,
            headings,
            image_ops,
            missing_assets: article.missing_assets.min(u16::MAX as usize) as u16,
            paint_peak_rss_bytes: paint_peak_rss_bytes(),
        },
    })
}
