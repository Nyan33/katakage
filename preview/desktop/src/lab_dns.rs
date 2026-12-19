//! Owned DNS acceptance fixture. The resolver can query only an explicitly
//! configured loopback TCP endpoint, and resolved addresses never authorize HTTP.
use super::lab_transport::{Error, Origin};
use hickory_resolver::{
    config::{NameServerConfig, ResolveHosts, ResolverConfig},
    name_server::TokioConnectionProvider,
    proto::{op::ResponseCode, xfer::Protocol, ProtoErrorKind},
    TokioResolver,
};
use std::{net::Ipv4Addr, time::Duration};
use url::Url;

const PROBE_NAMES: [&str; 4] = [
    "missing.katakage.example",
    "no-address.katakage.example",
    "failed.katakage.example",
    "found.katakage.example",
];

pub(super) fn allowed_probe(origin: Origin, url: &Url) -> bool {
    origin.dns_port().is_some()
        && url.scheme() == "https"
        && url.host_str().is_some_and(|s| PROBE_NAMES.contains(&s))
        && url.port_or_known_default() == Some(origin.port())
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

pub(super) async fn check(origin: Origin, url: &Url) -> Error {
    let Some(port) = origin.dns_port().filter(|_| allowed_probe(origin, url)) else {
        return Error::DeniedOrigin;
    };
    let Some(host) = url.host_str() else {
        return Error::DeniedOrigin;
    };
    let names = vec![NameServerConfig::new(
        (Ipv4Addr::LOCALHOST, port).into(),
        Protocol::Tcp,
    )];
    let config = ResolverConfig::from_parts(None, vec![], names);
    let mut builder =
        TokioResolver::builder_with_config(config, TokioConnectionProvider::default());
    let opts = builder.options_mut();
    opts.use_hosts_file = ResolveHosts::Never;
    opts.cache_size = 0;
    opts.attempts = 1;
    opts.timeout = Duration::from_secs(2);
    opts.edns0 = false;
    let resolver = builder.build();
    // Require a negative answer concerning exactly the requested name and
    // with an authority SOA. A timeout, server failure, referral or transport
    // error must never produce "this name does not exist".
    let Some(name) = hickory_resolver::Name::from_ascii(format!("{host}.")).ok() else {
        return Error::DeniedOrigin;
    };
    match tokio::time::timeout(Duration::from_secs(3), resolver.ipv4_lookup(name.clone())).await {
        Ok(Ok(_)) => Error::DnsAddressFoundNoDocument,
        Ok(Err(e)) => match e.proto().map(|p| p.kind()) {
            Some(ProtoErrorKind::NoRecordsFound {
                query,
                soa: Some(soa),
                response_code,
                trusted: true,
                ..
            }) if query.name() == &name && soa.name().zone_of(&name) => match response_code {
                ResponseCode::NXDomain => Error::DnsNotFound,
                ResponseCode::NoError => Error::DnsNoAddress,
                _ => Error::DnsUnavailable,
            },
            _ => Error::DnsUnavailable,
        },
        Err(_) => Error::DnsUnavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_tests_never_authorize_transport_or_resource_addresses() {
        let regular = Origin::new(8271).unwrap();
        let with_test = regular.with_dns_fixture(Some(8272)).unwrap();
        let missing = "https://missing.katakage.example:8271/";
        let article = with_test
            .typed("https://localhost:8271/index.html")
            .unwrap();
        assert!(regular.navigation(missing).is_err());
        assert!(with_test.navigation(missing).is_ok());
        assert!(with_test.typed(missing).is_err());
        assert!(with_test.follow(&article, missing).is_err());
        assert!(with_test
            .navigation("https://unrelated.katakage.example:8271/")
            .is_err());
        assert!(with_test
            .navigation("https://missing.katakage.example:8271/image.png")
            .is_err());
        assert!(with_test
            .navigation("https://missing.katakage.example:8272/")
            .is_err());
    }
}
