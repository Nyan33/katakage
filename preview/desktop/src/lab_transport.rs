//! Opt-in controlled HTTPS transport. Not enabled in the ordinary browser.
//! Origin validation precedes every request; network-controlled data stays in memory.
use katakage::web_document::{
    leading_stylesheet_imports, CssPiece, ImageMedia, Kind, StaticResources, WebMarkup,
};
use reqwest::{
    header::{
        HeaderMap, ACCEPT, ACCEPT_ENCODING, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_TYPE, LOCATION,
    },
    Certificate, Client, Response as ReqwestResponse,
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt,
    io::Read,
    net::{Ipv4Addr, SocketAddr},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use url::{Host, Url};

const HOST: &str = "localhost";
pub(super) const MAX_URL: usize = 2048;
pub(super) const HTML_LIMIT: usize = 2_000_000;
pub(super) const STYLE_LIMIT: usize = 262_144;
pub(super) const STYLE_WIRE_LIMIT: usize =
    STYLE_LIMIT + (katakage::web_document::MAX_STYLE_IMPORTS + 1) * (MAX_URL + 8) + 1;
pub(super) const IMAGE_LIMIT: usize = 2 * 1024 * 1024;
pub(super) const RETAINED_ASSET_LIMIT: usize = 4 * 1024 * 1024;
pub(super) const RESOURCE_LIMIT: usize = 48;
const TOTAL_LIMIT: usize = 6 * 1024 * 1024;
const REQUEST_LIMIT: usize = 48;
const DEADLINE: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Error {
    InvalidUrl,
    DeniedOrigin,
    InvalidTrust,
    DnsNotFound,
    DnsNoAddress,
    DnsUnavailable,
    DnsAddressFoundNoDocument,
    Transport,
    WorkerUnavailable,
    WorkerStopped,
    CertificateRejected(CertIssue),
    Timeout,
    Http(u16),
    Redirect,
    Format,
    TooLarge,
    Limit,
    LayoutLimit,
    PaintLimit,
    Superseded,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUrl => f.write_str("Enter an explicit HTTPS address for the local test server."),
            Self::DeniedOrigin => f.write_str("Only this session's approved HTTPS test origin is allowed. Local files and other origins are blocked."),
            Self::InvalidTrust => f.write_str("The test CA could not be loaded."),
            Self::DnsNotFound => f.write_str("The test resolver reported that this name does not exist."),
            Self::DnsNoAddress => f.write_str("The name has no IPv4 address in the test reply."),
            Self::DnsUnavailable => f.write_str("The test resolver did not finish the lookup."),
            Self::DnsAddressFoundNoDocument => f.write_str("The lookup succeeded; this test name does not authorize an HTTPS request."),
            Self::Transport => f.write_str("The test server could not be reached or the response was interrupted."),
            Self::CertificateRejected(_) => f.write_str("The test server certificate was rejected."),
            Self::Timeout => f.write_str("The test request did not complete before its timeout."),
            Self::WorkerUnavailable => f.write_str("The test network service stopped. Retry starts a fresh service."),
            Self::WorkerStopped => f.write_str("The test network service could not recover. Reopen this test browser."),
            Self::Http(code) => write!(f, "The test server returned HTTP {code}."),
            Self::Redirect => f.write_str("The test server sent an invalid or repeated redirect."),
            Self::Format => f.write_str("This test response is not a supported UTF-8 HTML document."),
            Self::TooLarge => f.write_str("The test response exceeds the page size limit."),
            Self::LayoutLimit => f.write_str(katakage::layout::WEB_LAYOUT_LIMIT_WARNING),
            Self::PaintLimit => f.write_str("This article exceeds the static paint limit."),
            Self::Limit => f.write_str("The test page exceeded the request or time limit."),
            Self::Superseded => f.write_str("Navigation was canceled."),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Origin {
    port: u16,
    dns_port: Option<u16>,
}
impl Origin {
    pub(super) fn new(port: u16) -> Result<Self, Error> {
        (port >= 1024)
            .then_some(Self {
                port,
                dns_port: None,
            })
            .ok_or(Error::DeniedOrigin)
    }
    pub(super) fn port(self) -> u16 {
        self.port
    }
    pub(super) fn dns_port(self) -> Option<u16> {
        self.dns_port
    }
    pub(super) fn with_dns_fixture(self, dns_port: Option<u16>) -> Result<Self, Error> {
        if dns_port.is_some_and(|p| p < 1024 || p == self.port) {
            return Err(Error::DeniedOrigin);
        }
        Ok(Self { dns_port, ..self })
    }
    fn socket(self) -> SocketAddr {
        (Ipv4Addr::LOCALHOST, self.port).into()
    }
    fn approve(self, url: Url) -> Result<Url, Error> {
        if url.scheme() != "https"
            || url.host() != Some(Host::Domain(HOST))
            || url.port_or_known_default() != Some(self.port)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.cannot_be_a_base()
        {
            return Err(Error::DeniedOrigin);
        }
        if url.as_str().len() > MAX_URL {
            return Err(Error::InvalidUrl);
        }
        Ok(url)
    }
    pub(super) fn typed(self, raw: &str) -> Result<Url, Error> {
        self.approve(parse_https_address(raw)?)
    }
    pub(super) fn navigation(self, raw: &str) -> Result<Url, Error> {
        let url = parse_https_address(raw)?;
        if super::lab_dns::allowed_probe(self, &url) {
            Ok(url)
        } else {
            self.approve(url)
        }
    }
    fn document_base(self, actual: &Url, declared: Option<&str>) -> Url {
        let mut chosen = declared
            .and_then(|r| self.follow(actual, r).ok())
            .unwrap_or_else(|| actual.clone());
        chosen.set_fragment(None);
        chosen
    }

    pub(super) fn follow(self, base: &Url, reference: &str) -> Result<Url, Error> {
        self.approve(base.clone())?;
        let reference = reference.trim_matches(' ');
        strict_reference(reference)?;
        self.approve(base.join(reference).map_err(|_| Error::InvalidUrl)?)
    }
}
pub(super) fn decoded_fragment(raw: &str) -> Option<std::borrow::Cow<'_, str>> {
    let decoded = percent_encoding::percent_decode_str(raw)
        .decode_utf8()
        .ok()?;
    if decoded.len() > MAX_URL || decoded.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(decoded)
}

fn parse_https_address(raw: &str) -> Result<Url, Error> {
    let raw = raw.trim();
    strict_reference(raw)?;
    if !raw
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
    {
        return Err(Error::InvalidUrl);
    }
    Url::parse(raw).map_err(|_| Error::InvalidUrl)
}

fn strict_reference(s: &str) -> Result<(), Error> {
    if s.is_empty() || s.len() > MAX_URL || s.contains('\\') || s.chars().any(|c| c.is_control()) {
        return Err(Error::InvalidUrl);
    }
    // Require no userinfo, including the empty '@' form discarded by URL normalization.
    if s.strip_prefix("//")
        .or_else(|| s.split_once("://").map(|(_, r)| r))
        .and_then(|authority| authority.split(['/', '?', '#']).next())
        .is_some_and(|authority| authority.contains('@'))
    {
        return Err(Error::DeniedOrigin);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub(super) enum CertIssue {
    UnknownIssuer = 1,
    WrongHostname = 2,
    Expired = 3,
    NotYetValid = 4,
    Missing = 5,
    Other = 6,
}
impl CertIssue {
    pub(super) fn from_wire(code: u16) -> Option<Self> {
        Some(match code {
            1 => Self::UnknownIssuer,
            2 => Self::WrongHostname,
            3 => Self::Expired,
            4 => Self::NotYetValid,
            5 => Self::Missing,
            6 => Self::Other,
            _ => return None,
        })
    }
    fn from_verifier(issue: &rustls::CertificateError) -> Self {
        use rustls::CertificateError as V;
        match issue {
            V::UnknownIssuer => Self::UnknownIssuer,
            V::NotValidForName | V::NotValidForNameContext { .. } => Self::WrongHostname,
            V::Expired | V::ExpiredContext { .. } => Self::Expired,
            V::NotValidYet | V::NotValidYetContext { .. } => Self::NotYetValid,
            _ => Self::Other,
        }
    }
}

/// The approved URL at which a request failed, after any validated redirects.
pub(super) struct Failure {
    pub(super) reason: Error,
    pub(super) at: Url,
}

pub(super) fn certificate_failure(e: &(dyn std::error::Error + 'static)) -> Option<Error> {
    // Match a verifier error type, not words in an error message. Some
    // platforms wrap the actual Rustls error inside std::io::Error, whose
    // source() may skip the wrapped value itself.
    let mut next = Some(e);
    for _ in 0..24 {
        let Some(cause) = next else { break };
        match cause.downcast_ref::<rustls::Error>() {
            Some(rustls::Error::InvalidCertificate(issue)) => {
                return Some(Error::CertificateRejected(CertIssue::from_verifier(issue)))
            }
            Some(rustls::Error::NoCertificatesPresented) => {
                return Some(Error::CertificateRejected(CertIssue::Missing))
            }
            _ => {}
        }
        next = cause
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
            .map(|inner| inner as &(dyn std::error::Error + 'static))
            .or_else(|| cause.source());
    }
    None
}

fn request_failure(e: reqwest::Error) -> Error {
    certificate_failure(&e).unwrap_or_else(|| {
        if e.is_timeout() {
            Error::Timeout
        } else {
            Error::Transport
        }
    })
}

enum ClientLane {
    Portable(Client),
    #[cfg(target_os = "linux")]
    Brokered(super::lab_broker_http::Client),
}
enum Response {
    Portable(ReqwestResponse),
    #[cfg(target_os = "linux")]
    Brokered(super::lab_broker_http::Response),
}
impl Response {
    fn headers(&self) -> &HeaderMap {
        match self {
            Self::Portable(r) => r.headers(),
            #[cfg(target_os = "linux")]
            Self::Brokered(r) => r.headers(),
        }
    }
    fn status(&self) -> u16 {
        match self {
            Self::Portable(r) => r.status().as_u16(),
            #[cfg(target_os = "linux")]
            Self::Brokered(r) => r.status(),
        }
    }
    fn endpoint(&self) -> Option<SocketAddr> {
        match self {
            Self::Portable(r) => r.remote_addr(),
            #[cfg(target_os = "linux")]
            Self::Brokered(r) => Some(r.endpoint),
        }
    }
    fn content_length(&self) -> Option<u64> {
        match self {
            Self::Portable(r) => r.content_length(),
            #[cfg(target_os = "linux")]
            Self::Brokered(r) => r.content_length(),
        }
    }
    async fn chunk(&mut self) -> Result<Option<bytes::Bytes>, Error> {
        match self {
            Self::Portable(r) => r.chunk().await.map_err(request_failure),
            #[cfg(target_os = "linux")]
            Self::Brokered(r) => r.chunk().await,
        }
    }
}
pub(super) struct Transport {
    origin: Origin,
    client: ClientLane,
}
#[derive(Clone)]
enum Content {
    Parsed {
        markup: WebMarkup,
        resources: Arc<StaticResources>,
    },
    #[cfg(target_os = "linux")]
    Projected {
        projection: Arc<katakage::remote_projection::RemoteProjection>,
        /// Opaque wire input kept only for a new child viewport. Never parsed
        /// in the desktop process when this lane was selected.
        packet: Arc<Packet>,
        abi: u32,
        renderer_peak: Option<usize>,
    },
}
#[derive(Clone)]
pub(super) struct Article {
    pub(super) url: Url,
    pub(super) link_base: Url,
    content: Content,
    pub(super) missing_assets: usize,
    /// Retain the live document only while its owning tab is active.
    pub(super) no_store: bool,
}

impl Article {
    pub(super) fn view(&self) -> katakage::view::View {
        match &self.content {
            Content::Parsed { markup, resources } => {
                katakage::view::View::web(markup, self.url.as_str(), resources.clone())
            }
            #[cfg(target_os = "linux")]
            Content::Projected { projection, .. } => {
                katakage::view::View::remote_projection(projection.clone())
            }
        }
    }

    pub(super) fn source_bytes(&self) -> usize {
        match &self.content {
            Content::Parsed { markup, .. } => markup.source_bytes(),
            #[cfg(target_os = "linux")]
            Content::Projected { packet, .. } => packet.source.len(),
        }
    }
    pub(super) fn cache_charge(&self) -> usize {
        match &self.content {
            Content::Parsed { markup, resources } => markup
                .cache_charge()
                .saturating_add(resources.cache_charge()),
            #[cfg(target_os = "linux")]
            Content::Projected {
                projection, packet, ..
            } => {
                let assets = packet
                    .assets
                    .iter()
                    .map(|(key, value)| key.len() + value.len())
                    .sum::<usize>();
                projection
                    .cache_charge()
                    .saturating_add(packet.source.len())
                    .saturating_add(assets)
            }
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn isolated(
        packet: Arc<Packet>,
        projection: katakage::remote_projection::RemoteProjection,
        abi: u32,
        missing_assets: usize,
        renderer_peak: Option<usize>,
    ) -> Self {
        Self {
            url: packet.url.clone(),
            link_base: packet.url.clone(),
            missing_assets,
            no_store: packet.no_store,
            content: Content::Projected {
                projection: Arc::new(projection),
                packet,
                abi,
                renderer_peak,
            },
        }
    }
    #[cfg(target_os = "linux")]
    pub(super) fn renderer_peak(&self) -> Option<usize> {
        match &self.content {
            Content::Projected { renderer_peak, .. } => *renderer_peak,
            Content::Parsed { .. } => None,
        }
    }
    #[cfg(target_os = "linux")]
    pub(super) fn isolated_parts(
        &self,
    ) -> Option<(
        &Arc<Packet>,
        &katakage::remote_projection::RemoteProjection,
        u32,
    )> {
        match &self.content {
            Content::Projected {
                packet,
                projection,
                abi,
                ..
            } => Some((packet, projection.as_ref(), *abi)),
            Content::Parsed { .. } => None,
        }
    }
}

impl fmt::Debug for Article {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LabArticle")
            .field("size", &self.source_bytes())
            .finish_non_exhaustive()
    }
}

struct Budget<'a> {
    count: usize,
    wire_bytes: usize,
    decoded_bytes: usize,
    until: Instant,
    canceled: &'a AtomicBool,
}
impl<'a> Budget<'a> {
    fn new(canceled: &'a AtomicBool) -> Self {
        Self {
            count: 0,
            wire_bytes: 0,
            decoded_bytes: 0,
            until: Instant::now() + DEADLINE,
            canceled,
        }
    }
    fn check(&self) -> Result<(), Error> {
        if self.canceled.load(Ordering::Acquire) {
            return Err(Error::Superseded);
        }
        if Instant::now() >= self.until {
            return Err(Error::Limit);
        }
        Ok(())
    }
    fn request(&mut self) -> Result<Duration, Error> {
        self.check()?;
        if self.count >= REQUEST_LIMIT {
            return Err(Error::Limit);
        }
        self.count += 1;
        Ok(self
            .until
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(4)))
    }
}
/// A linked sheet's final verified response URL and its directly imported
/// responses. The private pipe sends the inventory, not flattened rules.
pub(super) struct CssBundle {
    pub(super) final_url: Url,
    pub(super) main: Arc<str>,
    pub(super) imports: Vec<(Url, Arc<str>)>,
}
impl CssBundle {
    pub(super) fn charge(&self) -> usize {
        self.main.len()
            + self.final_url.as_str().len()
            + 9
            + self
                .imports
                .iter()
                .map(|(url, data)| url.as_str().len() + data.len() + 8)
                .sum::<usize>()
    }

    fn from_received(
        &self,
        origin: Origin,
        root_request: &Url,
    ) -> Result<(Vec<CssPiece>, usize), Error> {
        let final_url = origin.approve(self.final_url.clone())?;
        let root_key = network_address(root_request.clone());
        let final_key = network_address(final_url.clone());
        let requested: Vec<_> = leading_stylesheet_imports(&self.main)
            .into_iter()
            .map(|i| {
                let at = origin
                    .follow(&final_url, &i.reference)
                    .ok()
                    .map(network_address)
                    .filter(|url| *url != root_key && *url != final_key);
                (at, i.media)
            })
            .collect();

        let mut available = HashMap::new();
        for (addr, source) in &self.imports {
            if addr.fragment().is_some()
                || origin.approve(addr.clone()).is_err()
                || !requested
                    .iter()
                    .any(|(wanted, _)| wanted.as_ref() == Some(addr))
                || available.insert(addr, source).is_some()
            {
                return Err(Error::WorkerUnavailable);
            }
        }
        let mut room = STYLE_LIMIT
            .checked_sub(self.main.len())
            .ok_or(Error::TooLarge)?;
        let mut skipped = 0;
        let mut parts = Vec::new();
        for (addr, media) in requested {
            if let Some(data) = addr
                .as_ref()
                .and_then(|v| available.get(v))
                .filter(|data| data.len() <= room)
            {
                room -= data.len();
                parts.push(CssPiece {
                    source: (*data).clone(),
                    media,
                });
            } else {
                skipped += 1;
            }
        }
        parts.push(CssPiece {
            source: self.main.clone(),
            media: None,
        });
        Ok((parts, skipped))
    }
}
fn network_address(mut at: Url) -> Url {
    at.set_fragment(None);
    at
}

#[derive(Clone)]
pub(super) enum Payload {
    Css(Arc<CssBundle>),
    Picture(ImageMedia, Arc<[u8]>),
}
impl Payload {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Css(bundle) => bundle.charge(),
            Self::Picture(_, b) => b.len(),
        }
    }
    fn kind(&self) -> Kind {
        match self {
            Self::Css(_) => Kind::Stylesheet,
            Self::Picture(..) => Kind::Image,
        }
    }
}
/// Verified transport output, not a document/view or browser-state mutation.
#[derive(Clone)]
pub(super) struct Packet {
    pub(super) url: Url,
    pub(super) source: String,
    pub(super) assets: Vec<(String, Payload)>,
    pub(super) no_store: bool,
}
impl Packet {
    // The browser repeats policy checks and confirms membership in the parsed
    // article inventory before exposing any byte to its renderer.
    pub(super) fn mount(self, origin: Origin) -> Result<Article, Error> {
        let url = origin.approve(self.url)?;
        let markup = WebMarkup::parse(&self.source).map_err(|_| Error::Format)?;
        let link_base = origin.document_base(&url, markup.first_base_reference());
        let mut inventory: HashSet<_> = markup.asset_references().into_iter().collect();
        let mut resources = StaticResources::default();
        let mut skipped_imports = 0;
        for (reference, payload) in self.assets {
            let approved = origin
                .follow(&link_base, &reference)
                .map_err(|_| Error::WorkerUnavailable)?;
            if !inventory.remove(&(payload.kind(), reference.clone())) {
                return Err(Error::WorkerUnavailable);
            }
            let accepted = match payload {
                Payload::Css(data) => {
                    let (parts, skipped) = data.from_received(origin, &approved)?;
                    skipped_imports += skipped;
                    resources.add_style_group(reference, parts)
                }
                Payload::Picture(media, data) => resources.add_image(reference, media, data),
            };
            if !accepted {
                return Err(Error::WorkerUnavailable);
            }
        }
        Ok(Article {
            url,
            link_base,
            content: Content::Parsed {
                markup,
                resources: Arc::new(resources),
            },
            missing_assets: inventory.len() + skipped_imports,
            no_store: self.no_store,
        })
    }
}
/// Browser-assigned scope, shared by workspaces only when they use the same
/// identity container. This value never becomes an HTTP header or a DNS label.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Partition {
    pub(super) epoch: u64,
    pub(super) container: u64,
}
pub(super) struct TransportPool {
    origin: Origin,
    ca: Certificate,
    #[cfg(target_os = "linux")]
    brokered: Option<super::lab_broker_http::Config>,
    epoch: u64,
    clients: VecDeque<(u64, Transport)>,
}
impl TransportPool {
    pub(super) fn new(origin: Origin, pem: &[u8]) -> Result<Self, Error> {
        if pem.is_empty() || pem.len() > 64 * 1024 {
            return Err(Error::InvalidTrust);
        }
        let ca = Certificate::from_pem(pem).map_err(|_| Error::InvalidTrust)?;
        Ok(Self {
            origin,
            ca,
            #[cfg(target_os = "linux")]
            brokered: None,
            epoch: 0,
            clients: VecDeque::new(),
        })
    }

    #[cfg(target_os = "linux")]
    pub(super) fn new_brokered(
        origin: Origin,
        pem: &[u8],
        socket: super::lab_socketbroker::Client,
    ) -> Result<Self, Error> {
        if origin.dns_port().is_some() || socket.exact_endpoint() != origin.socket() {
            return Err(Error::DeniedOrigin);
        }
        let mut pool = Self::new(origin, pem)?;
        pool.brokered = Some(super::lab_broker_http::Config::new(pem, socket)?);
        Ok(pool)
    }
    fn new_for_partition(&self) -> Result<Transport, Error> {
        #[cfg(target_os = "linux")]
        if let Some(broker) = &self.brokered {
            return Ok(Transport {
                origin: self.origin,
                client: ClientLane::Brokered(broker.per_partition()?),
            });
        }
        Transport::new(self.origin, self.ca.clone())
    }
    pub(super) fn for_read(&mut self, p: Partition) -> Result<&Transport, Error> {
        if p.epoch < self.epoch {
            return Err(Error::Superseded);
        }
        if p.epoch > self.epoch {
            self.clients.clear();
            self.epoch = p.epoch;
        }
        let same = self.clients.iter().position(|(id, _)| *id == p.container);
        let item = if let Some(i) = same {
            self.clients
                .remove(i)
                .expect("position came from this bounded pool")
        } else {
            // Each Client builds its own validated TLS state and connection
            // pool. Neither an HTTP connection nor its resumption state is
            // offered to an unrelated in-memory container.
            (p.container, self.new_for_partition()?)
        };
        self.clients.push_front(item);
        self.clients.truncate(6);
        Ok(&self.clients.front().expect("just inserted").1)
    }
}
impl Transport {
    fn new(origin: Origin, ca: Certificate) -> Result<Self, Error> {
        let client = Client::builder()
            .use_rustls_tls()
            .https_only(true)
            .tls_built_in_root_certs(false)
            .add_root_certificate(ca)
            .no_proxy()
            .referer(false)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .http1_only()
            .connect_timeout(Duration::from_secs(2))
            .resolve(HOST, origin.socket())
            .pool_max_idle_per_host(1)
            .pool_idle_timeout(Duration::from_secs(8))
            .build()
            .map_err(|_| Error::InvalidTrust)?;
        Ok(Self {
            origin,
            client: ClientLane::Portable(client),
        })
    }
    async fn get(
        &self,
        start: Url,
        accept: &'static str,
        budget: &mut Budget<'_>,
    ) -> Result<(Url, Response), Failure> {
        let mut current = self
            .origin
            .approve(start.clone())
            .map_err(|reason| Failure { reason, at: start })?;
        for hop in 0..=3 {
            let mut network = current.clone();
            network.set_fragment(None);
            let fail = |reason| Failure {
                reason,
                at: current.clone(),
            };
            let timeout = budget.request().map_err(fail)?;
            if timeout.is_zero() {
                return Err(fail(Error::Limit));
            }
            let response = match &self.client {
                ClientLane::Portable(client) => client
                    .get(network)
                    .header(ACCEPT, accept)
                    .header(ACCEPT_ENCODING, "gzip, identity")
                    .timeout(timeout)
                    .send()
                    .await
                    .map(Response::Portable)
                    .map_err(request_failure),
                #[cfg(target_os = "linux")]
                ClientLane::Brokered(client) => client
                    .get(&network, accept, timeout)
                    .await
                    .map(Response::Brokered),
            }
            .map_err(fail)?;
            budget.check().map_err(fail)?;
            if response.endpoint() != Some(self.origin.socket()) {
                return Err(fail(Error::DeniedOrigin));
            }
            match response.status() {
                301 | 302 | 303 | 307 | 308 => {
                    let mut locations = response.headers().get_all(LOCATION).iter();
                    let reference = locations
                        .next()
                        .ok_or_else(|| fail(Error::Redirect))?
                        .to_str()
                        .map_err(|_| fail(Error::Redirect))?;
                    if hop == 3 || locations.next().is_some() {
                        return Err(fail(Error::Redirect));
                    }
                    // Only the validated next URL can result in a new request.
                    let mut next = self.origin.follow(&current, reference).map_err(fail)?;
                    if next.fragment().is_none() {
                        next.set_fragment(current.fragment());
                    }
                    if next == current {
                        return Err(fail(Error::Redirect));
                    }
                    current = next;
                }
                200 => return Ok((current, response)),
                code => return Err(fail(Error::Http(code))),
            }
        }
        Err(Failure {
            reason: Error::Redirect,
            at: current,
        })
    }
    pub(super) async fn fetch(&self, start: Url, canceled: &AtomicBool) -> Result<Packet, Failure> {
        let mut budget = Budget::new(canceled);
        let (url, html) = self.get(start, "text/html", &mut budget).await?;
        let fail = |reason| Failure {
            reason,
            at: url.clone(),
        };
        if media(&html).as_deref() != Some("text/html") {
            return Err(fail(Error::Format));
        }
        let mut no_store = restrict_retention(html.headers());
        let source = String::from_utf8(body(html, HTML_LIMIT, &mut budget).await.map_err(fail)?)
            .map_err(|_| fail(Error::Format))?;
        let markup = WebMarkup::parse(&source).map_err(|_| fail(Error::Format))?;
        let base = self
            .origin
            .document_base(&url, markup.first_base_reference());
        let list = markup.asset_references();
        drop(markup);
        let mut assets = Vec::new();
        let mut retained = 0;
        let mut fetched: HashMap<(Kind, String), Option<(Payload, bool)>> = HashMap::new();
        for (kind, raw) in list {
            match budget.check() {
                Ok(()) => {}
                Err(Error::Superseded) => return Err(fail(Error::Superseded)),
                _ => break,
            }
            let Ok(mut target) = self.origin.follow(&base, &raw) else {
                continue;
            };
            target.set_fragment(None);
            let key = (kind, target.as_str().to_owned());
            // A relative URL may be named by several references. Network
            // deduplication remains per document, not across origins or sessions.
            let payload = match fetched.entry(key) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let loaded = self.asset(kind, target, &mut budget).await.ok();
                    e.insert(loaded)
                }
            };
            if let Some((payload, transient)) = payload {
                if assets.len() < RESOURCE_LIMIT && payload.len() <= RETAINED_ASSET_LIMIT - retained
                {
                    no_store |= *transient;
                    retained += payload.len();
                    assets.push((raw, payload.clone()));
                }
            }
        }
        if canceled.load(Ordering::Acquire) {
            return Err(fail(Error::Superseded));
        }
        Ok(Packet {
            url,
            source,
            assets,
            no_store,
        })
    }
    async fn stylesheet(
        &self,
        start: Url,
        budget: &mut Budget<'_>,
    ) -> Result<(CssBundle, bool), Error> {
        let root_request = network_address(start.clone());
        let (final_url, response) = self
            .get(start, "text/css", budget)
            .await
            .map_err(|f| f.reason)?;
        if media(&response).as_deref() != Some("text/css") {
            return Err(Error::Format);
        }
        let mut transient = restrict_retention(response.headers());
        let main = String::from_utf8(body(response, STYLE_LIMIT, budget).await?)
            .map_err(|_| Error::Format)?;
        let mut room = STYLE_LIMIT - main.len();
        let final_key = network_address(final_url.clone());
        let mut seen: HashSet<_> = [root_request, final_key.clone()].into();
        let mut imports = Vec::new();
        for import in leading_stylesheet_imports(&main) {
            if room == 0 || budget.check().is_err() {
                break;
            }
            let Ok(raw) = self.origin.follow(&final_url, &import.reference) else {
                continue;
            };
            let at = network_address(raw);
            if !seen.insert(at.clone()) {
                continue;
            }
            let Ok((final_at, rest)) = self.get(at.clone(), "text/css", budget).await else {
                continue;
            };
            if network_address(final_at) == final_key || media(&rest).as_deref() != Some("text/css")
            {
                continue;
            }
            let private = restrict_retention(rest.headers());
            let Ok(data) = body(rest, room, budget).await else {
                continue;
            };
            let Ok(text) = String::from_utf8(data) else {
                continue;
            };
            transient |= private;
            room -= text.len();
            imports.push((at, text.into()));
        }
        Ok((
            CssBundle {
                final_url,
                main: main.into(),
                imports,
            },
            transient,
        ))
    }

    async fn asset(
        &self,
        kind: Kind,
        target: Url,
        budget: &mut Budget<'_>,
    ) -> Result<(Payload, bool), Error> {
        match kind {
            Kind::Stylesheet => {
                let (bundle, transient) = self.stylesheet(target, budget).await?;
                Ok((Payload::Css(Arc::new(bundle)), transient))
            }
            Kind::Image => {
                let (_, response) = self
                    .get(
                        target,
                        "image/png, image/jpeg, image/svg+xml, image/webp",
                        budget,
                    )
                    .await
                    .map_err(|f| f.reason)?;
                let kind = match media(&response).as_deref() {
                    Some("image/png") => ImageMedia::Png,
                    Some("image/jpeg") => ImageMedia::Jpeg,
                    Some("image/svg+xml") => ImageMedia::Svg,
                    Some("image/webp") => ImageMedia::WebP,
                    _ => return Err(Error::Format),
                };
                let transient = restrict_retention(response.headers());
                Ok((
                    Payload::Picture(kind, body(response, IMAGE_LIMIT, budget).await?.into()),
                    transient,
                ))
            }
        }
    }
}
// We have no validator/revalidation store in this lab. Treat no-cache as
// transient too for now, rather than replaying a response without validation.
fn restrict_retention(headers: &HeaderMap) -> bool {
    fn directive(value: &str) -> bool {
        let name = value.split_once('=').map_or(value, |(name, _)| name).trim();
        name.eq_ignore_ascii_case("no-store") || name.eq_ignore_ascii_case("no-cache")
    }
    headers.get_all(CACHE_CONTROL).iter().any(|head| {
        let Ok(value) = head.to_str() else {
            return true;
        };
        let (mut begin, mut quoted, mut escaped) = (0, false, false);
        for (i, c) in value.bytes().enumerate() {
            if escaped {
                escaped = false;
            } else if c == b'\\' && quoted {
                escaped = true;
            } else if c == b'"' {
                quoted = !quoted;
            } else if c == b',' && !quoted {
                if directive(&value[begin..i]) {
                    return true;
                }
                begin = i + 1;
            }
        }
        quoted || escaped || directive(&value[begin..])
    })
}

fn media(res: &Response) -> Option<String> {
    let mut heads = res.headers().get_all(CONTENT_TYPE).iter();
    let mime = heads.next()?.to_str().ok()?.split(';').next()?.trim();
    heads.next().is_none().then(|| mime.to_ascii_lowercase())
}
async fn body(mut resp: Response, limit: usize, budget: &mut Budget<'_>) -> Result<Vec<u8>, Error> {
    let mut encodings = resp.headers().get_all(CONTENT_ENCODING).iter();
    let gzip = match encodings.next() {
        None => false,
        Some(head) => match head.to_str().ok().map(str::trim) {
            Some(s) if s.eq_ignore_ascii_case("identity") => false,
            Some(s) if s.eq_ignore_ascii_case("gzip") => true,
            _ => return Err(Error::Format),
        },
    };
    if encodings.next().is_some() {
        return Err(Error::Format);
    }
    let decoded_cap = limit.min(TOTAL_LIMIT.saturating_sub(budget.decoded_bytes));
    // A streaming gzip header/trailer sometimes makes a tiny compressed file
    // slightly larger on the wire. Neither budget relies on Content-Length.
    let wire_cap = if gzip { limit + 2048 } else { decoded_cap }
        .min(TOTAL_LIMIT.saturating_sub(budget.wire_bytes));
    if resp.content_length().is_some_and(|n| n > wire_cap as u64) {
        return Err(Error::TooLarge);
    }
    let mut buf = Vec::new();
    loop {
        budget.check()?;
        let data = resp.chunk().await?;
        budget.check()?;
        let Some(chunk) = data else {
            break;
        };
        budget.wire_bytes = budget.wire_bytes.saturating_add(chunk.len());
        if chunk.len() > wire_cap.saturating_sub(buf.len()) {
            return Err(Error::TooLarge);
        }
        buf.extend_from_slice(&chunk);
    }
    if gzip {
        inflate_gzip(&buf, decoded_cap, budget)
    } else {
        budget.decoded_bytes += buf.len();
        Ok(buf)
    }
}

fn inflate_gzip(encoded: &[u8], cap: usize, budget: &mut Budget<'_>) -> Result<Vec<u8>, Error> {
    // Use the pooled Rust backend already pinned for the image stack. The
    // explicit representation budget is independent of compressed sizes.
    let mut decoder = flate2::bufread::GzDecoder::new(encoded);
    let mut run = [0; 8192];
    let mut decoded = Vec::new();
    loop {
        budget.check()?;
        let n = decoder.read(&mut run).map_err(|_| Error::Format)?;
        if n == 0 {
            break;
        }
        budget.decoded_bytes = budget.decoded_bytes.saturating_add(n);
        if n > cap.saturating_sub(decoded.len()) {
            return Err(Error::TooLarge);
        }
        decoded.extend_from_slice(&run[..n]);
    }
    if !decoder.into_inner().is_empty() {
        return Err(Error::Format);
    }
    budget.check()?;
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn received_import_inventory_requires_an_explicit_approved_parent_reference() {
        let origin = Origin::new(8449).unwrap();
        let base = origin
            .typed("https://localhost:8449/old/article.css")
            .unwrap();
        let final_url = origin
            .typed("https://localhost:8449/styles/article.css")
            .unwrap();
        let admitted = origin
            .typed("https://localhost:8449/styles/palette.css")
            .unwrap();
        let unrelated = origin
            .typed("https://localhost:8449/old/palette.css")
            .unwrap();
        let mut bundle = CssBundle {
            final_url,
            main: "@import './palette.css'; .heading{color:#abc}".into(),
            imports: vec![(admitted, ".heading{color:#123}".into())],
        };
        let (renderable, skipped) = bundle.from_received(origin, &base).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(renderable.len(), 2);
        bundle
            .imports
            .push((unrelated, ".heading{color:#f00}".into()));
        assert!(matches!(
            bundle.from_received(origin, &base),
            Err(Error::WorkerUnavailable)
        ));
    }

    #[test]
    fn cache_directives_respect_case_duplicates_and_quoted_commas() {
        let mut h = HeaderMap::new();
        h.append(
            CACHE_CONTROL,
            r#"max-age=900, ext="text,no-store,still text""#.parse().unwrap(),
        );
        assert!(!restrict_retention(&h));
        h.append(CACHE_CONTROL, "private, No-StOrE".parse().unwrap());
        assert!(restrict_retention(&h));
        h.clear();
        h.append(
            CACHE_CONTROL,
            "no-cache=extension, max-age=900".parse().unwrap(),
        );
        assert!(restrict_retention(&h));
        h.clear();
        h.append(CACHE_CONTROL, "ext=\"unclosed".parse().unwrap());
        assert!(restrict_retention(&h));
    }

    #[test]
    fn validated_gzip_obeys_the_decoded_content_budget() {
        use std::io::Write;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let source = b"<!doctype html><h1>Owned compressed article</h1>";
        gz.write_all(source).unwrap();
        let raw = gz.finish().unwrap();
        let live = AtomicBool::new(false);
        let mut budget = Budget::new(&live);
        assert_eq!(
            inflate_gzip(&raw, source.len(), &mut budget).unwrap(),
            source
        );
        let mut budget = Budget::new(&live);
        assert_eq!(
            inflate_gzip(&raw, source.len() - 1, &mut budget),
            Err(Error::TooLarge)
        );
        assert_eq!(
            inflate_gzip(&raw[..raw.len() - 1], source.len(), &mut Budget::new(&live)),
            Err(Error::Format)
        );
    }

    #[test]
    fn only_the_approved_https_origin_has_resource_authority() {
        let a = Origin::new(8449).unwrap();
        let b = a.typed("https://localhost:8449/learn/a").unwrap();
        assert_eq!(
            a.follow(&b, "../style/site.css").unwrap().as_str(),
            "https://localhost:8449/style/site.css"
        );
        assert_eq!(
            a.follow(&b, "#section").unwrap().as_str(),
            "https://localhost:8449/learn/a#section"
        );
        for denied in [
            "http://localhost:8449/",
            "//localhost:8450/denied",
            "https://other.invalid/",
            "https://127.0.0.1:8449/",
            "https://localhost./",
            "file:///test.txt",
            "katakage://local/index.html",
            "data:text/html,test",
            "https://reader@localhost:8449/",
            "https://@localhost:8449/",
        ] {
            assert!(a.follow(&b, denied).is_err(), "{denied}");
        }
        assert!(a.typed("localhost:8449/").is_err());
        assert!(a.typed("/learn/a").is_err());
        assert!(Origin::new(443).is_err());
    }
}
