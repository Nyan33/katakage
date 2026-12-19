//! HTTP/1 over a broker-issued stream. This path does not contain a DNS
//! resolver, proxy, cookie store, connector or alternative socket constructor.
use super::{
    lab_socketbroker,
    lab_transport::{certificate_failure, Error},
};
use http_body_util::{BodyExt, Empty};
use hyper::{
    body::{Bytes, Incoming},
    client::conn::http1,
    header, Request,
};
use hyper_util::rt::TokioIo;
use rustls::{
    pki_types::{pem::PemObject, CertificateDer, ServerName},
    ClientConfig, RootCertStore,
};
use std::{io, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    net::TcpStream,
    task::JoinHandle,
    time::{timeout_at, Instant},
};
use tokio_rustls::TlsConnector;
use url::Url;

#[derive(Clone)]
pub(super) struct Config {
    socket: Arc<lab_socketbroker::Client>,
    roots: RootCertStore,
}
impl Config {
    pub(super) fn new(pem: &[u8], socket: lab_socketbroker::Client) -> Result<Self, Error> {
        let mut roots = RootCertStore::empty();
        for certificate in CertificateDer::pem_slice_iter(pem) {
            roots
                .add(certificate.map_err(|_| Error::InvalidTrust)?)
                .map_err(|_| Error::InvalidTrust)?;
        }
        if roots.is_empty() {
            return Err(Error::InvalidTrust);
        }
        Ok(Self {
            socket: Arc::new(socket),
            roots,
        })
    }
    pub(super) fn per_partition(&self) -> Result<Client, Error> {
        // Each identity gets a fresh standard TLS configuration. Only the
        // ephemeral CA supplied by the owning fixture is trusted.
        let cfg =
            ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(|_| Error::InvalidTrust)?
                .with_root_certificates(self.roots.clone())
                .with_no_client_auth();
        Ok(Client {
            socket: self.socket.clone(),
            tls: TlsConnector::from(Arc::new(cfg)),
        })
    }
}
pub(super) struct Client {
    socket: Arc<lab_socketbroker::Client>,
    tls: TlsConnector,
}
impl Client {
    pub(super) async fn get(
        &self,
        url: &Url,
        accept: &'static str,
        timeout: Duration,
    ) -> Result<Response, Error> {
        let endpoint = self.socket.exact_endpoint();
        let port = endpoint.port();
        if url.scheme() != "https"
            || url.host_str() != Some("localhost")
            || url.port_or_known_default() != Some(port)
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(Error::DeniedOrigin);
        }
        let deadline = Instant::now() + timeout;
        let oper = async {
            let stream = self.socket.dial().map_err(io_failure)?;
            if stream.peer_addr().map_err(io_failure)? != endpoint {
                return Err(Error::DeniedOrigin);
            }
            let stream = TcpStream::from_std(stream).map_err(io_failure)?;
            // Standard TLS name checking is independent of the pinned network
            // endpoint, and cannot be changed by this process's input.
            let name = ServerName::try_from("localhost").map_err(|_| Error::InvalidTrust)?;
            let session = self.tls.connect(name, stream).await.map_err(io_failure)?;
            let mut http = http1::Builder::new();
            http.max_headers(64);
            http.max_buf_size(48 * 1024);
            let (mut sender, connection) = http
                .handshake(TokioIo::new(session))
                .await
                .map_err(|_| Error::Transport)?;
            let drive = tokio::spawn(async move {
                let _ = connection.await;
            });
            let drive = Driver(drive);
            let path = url
                .query()
                .map_or_else(|| url.path().to_owned(), |q| format!("{}?{q}", url.path()));
            let request = Request::get(path)
                .header(header::HOST, format!("localhost:{port}"))
                .header(header::ACCEPT, accept)
                .header(header::ACCEPT_ENCODING, "gzip, identity")
                .header(header::CONNECTION, "close")
                .body(Empty::<Bytes>::new())
                .map_err(|_| Error::InvalidUrl)?;
            let response = sender
                .send_request(request)
                .await
                .map_err(|_| Error::Transport)?;
            Ok(Response {
                response,
                endpoint,
                deadline,
                _driver: drive,
            })
        };
        timeout_at(deadline, oper)
            .await
            .map_err(|_| Error::Timeout)?
    }
}
fn io_failure(e: io::Error) -> Error {
    certificate_failure(&e).unwrap_or_else(|| {
        if e.kind() == io::ErrorKind::TimedOut || e.kind() == io::ErrorKind::WouldBlock {
            Error::Timeout
        } else {
            Error::Transport
        }
    })
}
struct Driver(JoinHandle<()>);
impl Drop for Driver {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(super) struct Response {
    response: hyper::Response<Incoming>,
    pub(super) endpoint: SocketAddr,
    deadline: Instant,
    _driver: Driver,
}
impl Response {
    pub(super) fn headers(&self) -> &header::HeaderMap {
        self.response.headers()
    }
    pub(super) fn status(&self) -> u16 {
        self.response.status().as_u16()
    }
    pub(super) fn content_length(&self) -> Option<u64> {
        self.headers()
            .get(header::CONTENT_LENGTH)?
            .to_str()
            .ok()?
            .parse()
            .ok()
    }
    pub(super) async fn chunk(&mut self) -> Result<Option<Bytes>, Error> {
        loop {
            let next = timeout_at(self.deadline, self.response.body_mut().frame())
                .await
                .map_err(|_| Error::Timeout)?;
            match next {
                None => return Ok(None),
                Some(Ok(frame)) => {
                    if let Ok(bytes) = frame.into_data() {
                        return Ok(Some(bytes));
                    }
                }
                Some(Err(_)) => return Err(Error::Transport),
            }
        }
    }
}
