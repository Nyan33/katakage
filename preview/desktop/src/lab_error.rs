//! Browser-owned copy; no server or renderer provides any status text or action.
use super::lab_transport::{CertIssue, Error};
use url::Url;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Kind {
    DnsNotFound,
    DnsNoAddress,
    DnsUnavailable,
    DnsAddressFoundNoDocument,
    PageNotFound(u16),
    HttpResponse(u16),
    NetworkFailure,
    WorkerUnavailable,
    WorkerStopped,
    CertificateRejected(CertIssue),
    Timeout,
    LayoutLimit,
    PaintLimit,
}
pub(super) struct ErrorPage {
    kind: Kind,
    at: Url,
    original: Url,
    pub(super) expanded: bool,
}
impl ErrorPage {
    pub(super) fn from_failure(reason: Error, at: Url, original: Url) -> Option<Self> {
        let kind = match reason {
            Error::Http(code @ (404 | 410)) => Kind::PageNotFound(code),
            Error::Http(code @ (204 | 400..=599)) => Kind::HttpResponse(code),
            Error::Transport => Kind::NetworkFailure,
            Error::DnsNotFound => Kind::DnsNotFound,
            Error::DnsNoAddress => Kind::DnsNoAddress,
            Error::DnsUnavailable => Kind::DnsUnavailable,
            Error::DnsAddressFoundNoDocument => Kind::DnsAddressFoundNoDocument,
            Error::WorkerUnavailable => Kind::WorkerUnavailable,
            Error::WorkerStopped => Kind::WorkerStopped,
            Error::CertificateRejected(issue) => Kind::CertificateRejected(issue),
            Error::Timeout => Kind::Timeout,
            Error::LayoutLimit => Kind::LayoutLimit,
            Error::PaintLimit => Kind::PaintLimit,
            _ => return None,
        };
        Some(Self {
            kind,
            at,
            original,
            expanded: false,
        })
    }
    pub(super) fn address(&self) -> &str {
        self.at.as_str()
    }
    pub(super) fn retry(&self) -> Option<Url> {
        // Deliberately no click-through, exception, or retry action for an
        // untrusted connection. A new typed address uses the same verifier.
        let allowed = match self.kind {
            Kind::CertificateRejected(_)
            | Kind::WorkerStopped
            | Kind::DnsAddressFoundNoDocument => false,
            Kind::HttpResponse(code) => matches!(code, 408 | 425 | 429 | 500..=599),
            _ => true,
        };
        allowed.then(|| self.original.clone())
    }
    pub(super) fn unsafe_connection(&self) -> bool {
        matches!(self.kind, Kind::CertificateRejected(_))
    }
    pub(super) fn copy(&self) -> (&'static str, &'static str, &'static str, String) {
        match self.kind {
            Kind::DnsNotFound => (
                "ADDRESS NOT FOUND",
                "This address could not be found",
                "The domain name could not be resolved. Check the spelling and try again.",
                "DNS reported that this name does not exist. The browser did not connect to a server.".into(),
            ),
            Kind::DnsNoAddress => (
                "NO ADDRESS IN DNS",
                "This name has no IPv4 address",
                "The resolver responded, but did not return an address the test browser can use.",
                "DNS did not report that this name is missing. No HTTPS request was made.".into(),
            ),
            Kind::DnsUnavailable => (
                "DNS UNAVAILABLE",
                "The address lookup did not finish",
                "The resolver failed to answer successfully. Try again.",
                "There is no verified answer about whether this name exists. No HTTPS request was made.".into(),
            ),
            Kind::DnsAddressFoundNoDocument => (
                "DNS CHECK ONLY",
                "The lookup succeeded",
                "This name is part of the resolver test, not the allowed HTTPS origin.",
                "A DNS answer does not authorize another destination. No HTTPS request was made.".into(),
            ),
            Kind::PageNotFound(code) => (
                "HTTPS CONNECTION VERIFIED",
                "This page could not be found",
                if code == 410 { "The server reported that this page is no longer available." } else { "The server responded, but did not find a page at this address." },
                format!("HTTP {code}. The server's certificate was verified for this address. This does not say whether any other content is safe."),
            ),
            Kind::HttpResponse(code) => {
                let (title, body) = match code {
                    204 => ("There is no page content", "The server completed the request without sending a page."),
                    401 => ("This page requires a sign-in", "The server requires credentials. This test browser does not send logins."),
                    403 => ("This page is not accessible", "The server refused access to this page."),
                    408 => ("The server timed out", "The server reported that it did not receive the request in time."),
                    425 => ("The server asked to try again", "The server did not process this request."),
                    429 => ("The server is receiving too many requests", "Wait a moment before trying this page again."),
                    503 => ("The server is temporarily unavailable", "The server could not serve this page right now."),
                    500..=599 => ("The server could not complete the request", "The server encountered a problem while preparing this page."),
                    _ => ("The server did not provide this page", "The server did not accept the request for this page."),
                };
                ("HTTPS CONNECTION VERIFIED", title, body,
                    format!("HTTP {code}. The server responded over verified HTTPS. This does not say whether any other content is safe."))
            }
            Kind::NetworkFailure => (
                "PAGE NOT LOADED",
                "The connection did not complete",
                "The connection could not be completed. Check the connection and try again.",
                "No document was loaded. The server may be stopped, slow, or may have closed the connection early. This is not a DNS or certificate warning.".into(),
            ),
            Kind::WorkerUnavailable => (
                "TEST NETWORK SERVICE UNAVAILABLE",
                "The test network service stopped",
                "The page was not loaded. Retry starts a fresh test network service.",
                "Katakage did not receive a valid response from its separate test network process. Retry keeps the same approved address and certificate checks.".into(),
            ),
            Kind::WorkerStopped => (
                "TEST NETWORK SERVICE UNAVAILABLE",
                "The test network service did not recover",
                "Reopen the test browser to start a new session.",
                "The recovery attempts are exhausted. No conclusion was reached about the address or server.".into(),
            ),
            Kind::LayoutLimit => (
                "DISPLAY LIMIT",
                "This article could not be displayed",
                "Katakage stopped preparing this article at its layout limit.",
                "The response was received but exceeded the work allowed for a static document. No partial article was shown.".into(),
            ),
            Kind::PaintLimit => (
                "DISPLAY LIMIT",
                "This article could not be displayed",
                "Katakage stopped preparing this article at its paint limit.",
                "The response was received but its visible layers exceeded the static painting budget. No partial article was shown.".into(),
            ),
            Kind::Timeout => (
                "PAGE NOT LOADED",
                "The connection timed out",
                "The server did not send a complete response in time.",
                "This request exceeded its response deadline. It does not mean the address is missing or that the certificate is invalid.".into(),
            ),
            Kind::CertificateRejected(issue) => (
                "CONNECTION NOT TRUSTED",
                "This connection is not private",
                "Katakage could not verify the server's certificate and did not open the page.",
                format!("{} No HTTP request was sent over this connection. Katakage does not offer a way to bypass this check.", match issue {
                    CertIssue::UnknownIssuer => "The certificate authority is not trusted by this session.",
                    CertIssue::WrongHostname => "The certificate does not match the requested hostname.",
                    CertIssue::Expired => "The certificate has expired.",
                    CertIssue::NotYetValid => "The certificate is not valid yet.",
                    CertIssue::Missing => "The server did not supply a certificate.",
                    CertIssue::Other => "The server's certificate was rejected.",
                }),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_and_transport_states_are_distinct() {
        let u = Url::parse("https://localhost:8449/old").unwrap();
        let v = Url::parse("https://localhost:8449/new").unwrap();
        let a = ErrorPage::from_failure(Error::Http(404), v.clone(), u.clone()).unwrap();
        assert_eq!(a.retry(), Some(u.clone()));
        assert_eq!(a.address(), v.as_str());
        assert_eq!(a.copy().0, "HTTPS CONNECTION VERIFIED");
        assert!(!a.unsafe_connection());
        let b = ErrorPage::from_failure(
            Error::CertificateRejected(CertIssue::WrongHostname),
            v.clone(),
            v.clone(),
        )
        .unwrap();
        assert!(b.retry().is_none() && b.unsafe_connection());
        assert!(b.copy().3.contains("No HTTP request"));
        let c = ErrorPage {
            kind: Kind::DnsNotFound,
            at: v.clone(),
            original: u,
            expanded: false,
        };
        assert_eq!(c.copy().0, "ADDRESS NOT FOUND");
        let d = ErrorPage::from_failure(Error::Transport, v.clone(), v.clone()).unwrap();
        assert_eq!(d.copy().0, "PAGE NOT LOADED");
        let service = ErrorPage::from_failure(Error::Http(503), v.clone(), v.clone()).unwrap();
        assert_eq!(service.copy().1, "The server is temporarily unavailable");
        assert_eq!(service.retry(), Some(v.clone()));
        let identity = ErrorPage::from_failure(Error::Http(401), v.clone(), v.clone()).unwrap();
        assert_eq!(identity.copy().1, "This page requires a sign-in");
        assert!(identity.retry().is_none() && !identity.unsafe_connection());
        assert!(ErrorPage::from_failure(Error::DeniedOrigin, v.clone(), v).is_none());
    }
}
