//! Bounded, private pipe format between the lab UI and its transport-only child.
//! No path, profile, cookie, renderer command, or operating-system handle crosses it.
use super::lab_transport::{
    CertIssue, CssBundle, Error, Failure, Origin, Packet, Partition, Payload, HTML_LIMIT,
    IMAGE_LIMIT, MAX_URL, RESOURCE_LIMIT, RETAINED_ASSET_LIMIT, STYLE_LIMIT, STYLE_WIRE_LIMIT,
};
use katakage::web_document::{ImageMedia, MAX_STYLE_IMPORTS};
use std::io::{self, Read, Write};
use url::Url;

const MAGIC: [u8; 4] = *b"KTH7";
pub(super) const COMMAND_CAP: usize = 65_536 + 32;
pub(super) const RECEIPT_CAP: usize = HTML_LIMIT + RETAINED_ASSET_LIMIT + 125_000;
pub(super) const CA_CAP: usize = 65_536;

pub(super) fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid Katakage transport message",
    )
}

pub(super) fn read_frame(r: &mut impl Read, cap: usize) -> io::Result<Option<Vec<u8>>> {
    let mut prefix = [0; 8];
    loop {
        match r.read(&mut prefix[..1]) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    r.read_exact(&mut prefix[1..])?;
    if prefix[..4] != MAGIC {
        return Err(invalid());
    }
    let size = u32::from_be_bytes(prefix[4..].try_into().unwrap()) as usize;
    if size == 0 || size > cap {
        return Err(invalid());
    }
    let mut body = vec![0; size];
    r.read_exact(&mut body)?;
    Ok(Some(body))
}

pub(super) fn write_frame(w: &mut impl Write, body: &[u8], cap: usize) -> io::Result<()> {
    if body.is_empty() || body.len() > cap {
        return Err(invalid());
    }
    w.write_all(&MAGIC)?;
    w.write_all(&(body.len() as u32).to_be_bytes())?;
    w.write_all(body)?;
    w.flush()
}

fn bytes(out: &mut Vec<u8>, value: &[u8]) {
    out.extend_from_slice(&(value.len() as u32).to_be_bytes());
    out.extend_from_slice(value);
}
struct Fields<'a>(&'a [u8]);
impl<'a> Fields<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if n > self.0.len() {
            return Err(invalid());
        }
        let (field, rest) = self.0.split_at(n);
        self.0 = rest;
        Ok(field)
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn bytes(&mut self, limit: usize) -> io::Result<&'a [u8]> {
        let n = self.u32()? as usize;
        if n > limit {
            return Err(invalid());
        }
        self.take(n)
    }
    fn text(&mut self, limit: usize) -> io::Result<&'a str> {
        std::str::from_utf8(self.bytes(limit)?).map_err(|_| invalid())
    }
    fn url(&mut self, origin: Origin) -> io::Result<Url> {
        origin.typed(self.text(MAX_URL)?).map_err(|_| invalid())
    }
    fn navigation_url(&mut self, origin: Origin) -> io::Result<Url> {
        origin
            .navigation(self.text(MAX_URL)?)
            .map_err(|_| invalid())
    }
    fn end(&self) -> io::Result<()> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

pub(super) fn hello(origin: Origin, ca: &[u8]) -> Vec<u8> {
    let mut out = vec![b'H'];
    out.extend_from_slice(&origin.port().to_be_bytes());
    out.extend_from_slice(&origin.dns_port().unwrap_or_default().to_be_bytes());
    bytes(&mut out, ca);
    out
}
pub(super) fn parse_hello(raw: &[u8]) -> io::Result<(Origin, &[u8])> {
    let mut r = Fields(raw);
    if r.u8()? != b'H' {
        return Err(invalid());
    }
    let https_port = r.u16()?;
    let dns_port = r.u16()?;
    let origin = Origin::new(https_port)
        .and_then(|origin| origin.with_dns_fixture((dns_port != 0).then_some(dns_port)))
        .map_err(|_| invalid())?;
    let ca = r.bytes(CA_CAP)?;
    r.end()?;
    Ok((origin, ca))
}
pub(super) fn ready(id: u32, sandbox_abi: u32) -> Vec<u8> {
    let mut out = vec![b'R'];
    out.extend_from_slice(&id.to_be_bytes());
    out.extend_from_slice(&sandbox_abi.to_be_bytes());
    out
}
pub(super) fn parse_ready(frame: &[u8], id: u32, expected_sandbox: u32) -> io::Result<()> {
    let mut r = Fields(frame);
    if r.u8()? != b'R' || r.u32()? != id || id == std::process::id() || r.u32()? != expected_sandbox
    {
        return Err(invalid());
    }
    r.end()
}

pub(super) enum Command {
    Read(u64, Partition, Url),
    Cancel(u64),
}
impl Command {
    pub(super) fn encode(&self) -> Vec<u8> {
        let (mut out, id) = match self {
            Self::Read(id, _, _) => (vec![b'L'], id),
            Self::Cancel(id) => (vec![b'C'], id),
        };
        out.extend_from_slice(&id.to_be_bytes());
        if let Self::Read(_, p, v) = self {
            out.extend_from_slice(&p.epoch.to_be_bytes());
            out.extend_from_slice(&p.container.to_be_bytes());
            bytes(&mut out, v.as_str().as_bytes());
        }
        out
    }
    pub(super) fn decode(raw: &[u8], origin: Origin) -> io::Result<Self> {
        let mut r = Fields(raw);
        let tag = r.u8()?;
        let id = r.u64()?;
        if id == 0 {
            return Err(invalid());
        }
        let cmd = match tag {
            b'L' => Self::Read(
                id,
                Partition {
                    epoch: r.u64()?,
                    container: r.u64()?,
                },
                r.navigation_url(origin)?,
            ),
            b'C' => Self::Cancel(id),
            _ => return Err(invalid()),
        };
        r.end()?;
        Ok(cmd)
    }
}

pub(super) fn reply(id: u64, result: Result<Packet, Failure>) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    out.push(if result.is_ok() { b'D' } else { b'E' });
    out.extend_from_slice(&id.to_be_bytes());
    match result {
        Ok(p) => {
            bytes(&mut out, p.url.as_str().as_bytes());
            bytes(&mut out, p.source.as_bytes());
            out.push(u8::from(p.no_store));
            if p.assets.len() > RESOURCE_LIMIT {
                return Err(invalid());
            }
            out.push(p.assets.len() as u8);
            for (reference, payload) in p.assets {
                match payload {
                    Payload::Css(s) => {
                        if s.imports.len() > MAX_STYLE_IMPORTS || s.charge() > STYLE_WIRE_LIMIT {
                            return Err(invalid());
                        }
                        out.push(0);
                        bytes(&mut out, reference.as_bytes());
                        out.extend_from_slice(&(s.charge() as u32).to_be_bytes());
                        bytes(&mut out, s.final_url.as_str().as_bytes());
                        bytes(&mut out, s.main.as_bytes());
                        out.push(s.imports.len() as u8);
                        for (url, source) in &s.imports {
                            bytes(&mut out, url.as_str().as_bytes());
                            bytes(&mut out, source.as_bytes());
                        }
                    }
                    Payload::Picture(media, data) => {
                        out.push(match media {
                            ImageMedia::Png => 1,
                            ImageMedia::Jpeg => 2,
                            ImageMedia::Svg => 3,
                            ImageMedia::WebP => 4,
                        });
                        bytes(&mut out, reference.as_bytes());
                        bytes(&mut out, &data);
                    }
                }
            }
        }
        Err(f) => {
            bytes(&mut out, f.at.as_str().as_bytes());
            let (kind, status) = match f.reason {
                Error::InvalidUrl => (0, 0),
                Error::DeniedOrigin => (1, 0),
                Error::InvalidTrust => (2, 0),
                Error::Transport => (3, 0),
                Error::DnsNotFound => (16, 0),
                Error::DnsNoAddress => (17, 0),
                Error::DnsUnavailable => (18, 0),
                Error::DnsAddressFoundNoDocument => (19, 0),
                Error::CertificateRejected(issue) => (4, issue as u16),
                Error::Timeout => (12, 0),
                Error::LayoutLimit => (13, 0),
                Error::PaintLimit => (15, 0),
                Error::Http(code) => (5, code),
                Error::Redirect => (6, 0),
                Error::Format => (7, 0),
                Error::TooLarge => (8, 0),
                Error::Limit => (9, 0),
                Error::Superseded => (10, 0),
                Error::WorkerUnavailable => (11, 0),
                Error::WorkerStopped => (14, 0),
            };
            out.push(kind);
            out.extend_from_slice(&status.to_be_bytes());
        }
    }
    Ok(out)
}

pub(super) type Reply = Result<Packet, Failure>;
// A canceled job may have finished as its Cancel message was on the wire.
// Its earlier identity must not authorize decoding or mounting the old result.
pub(super) fn parse_reply(body: &[u8], expected: u64, origin: Origin) -> io::Result<Option<Reply>> {
    let mut r = Fields(body);
    let status = r.u8()?;
    let id = r.u64()?;
    if id == 0 || id > expected {
        return Err(invalid());
    }
    if id < expected {
        return Ok(None);
    }
    let at = match status {
        b'D' => r.url(origin)?,
        b'E' => r.navigation_url(origin)?,
        _ => return Err(invalid()),
    };
    let result = match status {
        b'D' => {
            let source = r.text(HTML_LIMIT)?.to_owned();
            let no_store = match r.u8()? {
                0 => false,
                1 => true,
                _ => return Err(invalid()),
            };
            let count = usize::from(r.u8()?);
            if count > RESOURCE_LIMIT {
                return Err(invalid());
            }
            let mut assets = Vec::with_capacity(count);
            let mut remaining = RETAINED_ASSET_LIMIT;
            for _ in 0..count {
                let kind = r.u8()?;
                let key = r.text(MAX_URL)?.to_owned();
                let cap = remaining.min(if kind == 0 {
                    STYLE_WIRE_LIMIT
                } else {
                    IMAGE_LIMIT
                });
                let b = r.bytes(cap)?;
                remaining -= b.len();
                let data = match kind {
                    0 => {
                        let mut css = Fields(b);
                        let final_url = css.url(origin)?;
                        let main = css.text(STYLE_LIMIT)?.into();
                        let count = usize::from(css.u8()?);
                        if count > MAX_STYLE_IMPORTS {
                            return Err(invalid());
                        }
                        let mut room = STYLE_LIMIT - std::sync::Arc::<str>::as_ref(&main).len();
                        let mut imports = Vec::with_capacity(count);
                        for _ in 0..count {
                            let url = css.url(origin)?;
                            let text = css.text(room)?;
                            room -= text.len();
                            imports.push((url, text.into()));
                        }
                        css.end()?;
                        Payload::Css(std::sync::Arc::new(CssBundle {
                            final_url,
                            main,
                            imports,
                        }))
                    }
                    1 => Payload::Picture(ImageMedia::Png, b.into()),
                    2 => Payload::Picture(ImageMedia::Jpeg, b.into()),
                    3 => Payload::Picture(ImageMedia::Svg, b.into()),
                    4 => Payload::Picture(ImageMedia::WebP, b.into()),
                    _ => return Err(invalid()),
                };
                assets.push((key, data));
            }
            Ok(Packet {
                url: at,
                source,
                assets,
                no_store,
            })
        }
        b'E' => {
            let kind = r.u8()?;
            let http = r.u16()?;
            let reason = match (kind, http) {
                (0, 0) => Error::InvalidUrl,
                (1, 0) => Error::DeniedOrigin,
                (2, 0) => Error::InvalidTrust,
                (3, 0) => Error::Transport,
                (16, 0) if super::lab_dns::allowed_probe(origin, &at) => Error::DnsNotFound,
                (17, 0) if super::lab_dns::allowed_probe(origin, &at) => Error::DnsNoAddress,
                (18, 0) if super::lab_dns::allowed_probe(origin, &at) => Error::DnsUnavailable,
                (19, 0) if super::lab_dns::allowed_probe(origin, &at) => {
                    Error::DnsAddressFoundNoDocument
                }
                (4, issue) => {
                    Error::CertificateRejected(CertIssue::from_wire(issue).ok_or_else(invalid)?)
                }
                (12, 0) => Error::Timeout,
                (13, 0) => Error::LayoutLimit,
                (15, 0) => Error::PaintLimit,
                (5, 100..=599) => Error::Http(http),
                (6, 0) => Error::Redirect,
                (7, 0) => Error::Format,
                (8, 0) => Error::TooLarge,
                (9, 0) => Error::Limit,
                (10, 0) => Error::Superseded,
                (11, 0) => Error::WorkerUnavailable,
                (14, 0) => Error::WorkerStopped,
                _ => return Err(invalid()),
            };
            Err(Failure { at, reason })
        }
        _ => return Err(invalid()),
    };
    r.end()?;
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_message_bounds_and_owned_roundtrip() {
        let o = Origin::new(8450).unwrap();
        let loc = o
            .typed("https://localhost:8450/field-reading.html")
            .unwrap();
        let seed = hello(o, b"example test CA data");
        let (origin, v) = parse_hello(&seed).unwrap();
        assert_eq!(v, b"example test CA data");
        let scope = Partition {
            epoch: 2,
            container: 5,
        };
        let raw = Command::Read(3, scope, loc.clone()).encode();
        let mut pipe = Vec::new();
        write_frame(&mut pipe, &raw, COMMAND_CAP).unwrap();
        assert!(read_frame(&mut pipe.as_slice(), raw.len() - 1).is_err());
        assert!(read_frame(&mut &pipe[..pipe.len() - 1], COMMAND_CAP).is_err());
        let message = read_frame(&mut pipe.as_slice(), COMMAND_CAP)
            .unwrap()
            .unwrap();
        assert!(
            matches!(Command::decode(&message, origin).unwrap(), Command::Read(3, p, url) if p == scope && url == loc)
        );
        let out = reply(
            3,
            Ok(Packet {
                url: loc,
                source: "<title>Field Reading</title><link rel=stylesheet href=page.css>".into(),
                assets: vec![(
                    "page.css".into(),
                    Payload::Css(std::sync::Arc::new(CssBundle {
                        final_url: origin.typed("https://localhost:8450/page.css").unwrap(),
                        main: "@import 'colors.css';body{color:#eef}".into(),
                        imports: vec![(
                            origin.typed("https://localhost:8450/colors.css").unwrap(),
                            "p{color:#d39}".into(),
                        )],
                    })),
                )],
                no_store: true,
            }),
        )
        .unwrap();
        assert!(parse_reply(&out, 4, origin).unwrap().is_none());
        let packet = match parse_reply(&out, 3, origin).unwrap() {
            Some(Ok(p)) => p,
            _ => panic!("missing packet"),
        };
        let article = packet.mount(origin).unwrap();
        assert_eq!(article.missing_assets, 0);
        assert!(article.no_store);
        assert!(parse_reply(&out, 2, origin).is_err());
    }
}
