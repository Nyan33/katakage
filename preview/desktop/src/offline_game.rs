//! Passive operating-system state for the optional offline game. Never resolves,
//! connects to, sends a request to, or remembers the entered address. A local
//! document error or unsupported website is not itself an offline signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Connectivity {
    Offline,
    Online,
    Unknown,
}
/// Only explicit external http(s) navigation from the address bar can use this
/// fallback. In-document links, private/local hosts, credentials and arbitrary
/// inputs keep the usual local-only error handling. No URL is returned or saved.
pub(crate) fn fallback_for(
    raw: &str,
    link: bool,
    standalone: bool,
    observe: impl FnOnce() -> Connectivity,
) -> bool {
    !link && !standalone && external_address(raw) && observe() == Connectivity::Offline
}
fn external_address(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() > 4096
        || s.chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return false;
    }
    let Some((scheme, rest)) = s.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = if let Some((host, port)) = authority.rsplit_once(':') {
        if port.is_empty()
            || !port.bytes().all(|c| c.is_ascii_digit())
            || port.parse::<u16>().ok().filter(|n| *n != 0).is_none()
        {
            return false;
        }
        host
    } else {
        authority
    };
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.len() > 253 {
        return false;
    }
    let mut labels = host.split('.');
    let Some(first) = labels.next() else {
        return false;
    };
    let good = |s: &str| {
        !s.is_empty()
            && s.len() <= 63
            && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
            && !s.starts_with('-')
            && !s.ends_with('-')
    };
    if !good(first) {
        return false;
    }
    let mut right = None;
    for label in labels {
        if !good(label) {
            return false;
        }
        right = Some(label);
    }
    let Some(tld) = right else {
        return false;
    };
    if tld.len() < 2 || !tld.bytes().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    ![
        "localhost",
        "local",
        "internal",
        "lan",
        "home",
        "intranet",
        "onion",
        "invalid",
        "test",
        "example",
        "arpa",
    ]
    .iter()
    .any(|v| tld.eq_ignore_ascii_case(v))
}
#[cfg(target_os = "windows")]
fn windows_hint(code: u32, level: i32) -> Connectivity {
    use windows_sys::Win32::Networking::WinSock::{
        NetworkConnectivityLevelHintInternetAccess, NetworkConnectivityLevelHintNone,
    };
    if code != 0 {
        return Connectivity::Unknown;
    }
    if level == NetworkConnectivityLevelHintNone {
        Connectivity::Offline
    } else if level == NetworkConnectivityLevelHintInternetAccess {
        Connectivity::Online
    } else {
        Connectivity::Unknown
    }
}
#[cfg(target_os = "windows")]
pub(crate) fn observed() -> Connectivity {
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::GetNetworkConnectivityHint,
        Networking::WinSock::NL_NETWORK_CONNECTIVITY_HINT,
    };
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    // Windows supplies an aggregate NCSI hint; this function requests neither
    // a probe nor any interface identities. Ambiguous/captive/LAN-only states
    // are not treated as definite offline.
    let code = unsafe { GetNetworkConnectivityHint(&mut hint) };
    windows_hint(code, hint.ConnectivityLevel)
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) fn observed() -> Connectivity {
    struct Owned(*mut libc::ifaddrs);
    impl Drop for Owned {
        fn drop(&mut self) {
            unsafe { libc::freeifaddrs(self.0) }
        }
    }
    let mut ptr = std::ptr::null_mut();
    // getifaddrs is a local kernel query. Read flags only; do not copy, log or
    // inspect interface names, addresses, identifiers or packet content.
    if unsafe { libc::getifaddrs(&mut ptr) } != 0 || ptr.is_null() {
        return Connectivity::Unknown;
    }
    let all = Owned(ptr);
    let mut entry = all.0;
    let mut saw_loopback = false;
    let mut left = 8192;
    while !entry.is_null() && left > 0 {
        let iface = unsafe { &*entry };
        let flags = iface.ifa_flags as u32;
        if flags & libc::IFF_LOOPBACK as u32 != 0 {
            saw_loopback = true;
        } else if flags & libc::IFF_UP as u32 != 0 {
            return Connectivity::Unknown;
        }
        entry = iface.ifa_next;
        left -= 1;
    }
    // A configured interface isn't proof of Internet access. The only positive
    // result here is the conservative absence of any enabled non-loopback link.
    if entry.is_null() && saw_loopback {
        Connectivity::Offline
    } else {
        Connectivity::Unknown
    }
}
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
pub(crate) fn observed() -> Connectivity {
    Connectivity::Unknown
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_genuine_offline_observation_on_an_explicit_web_address_can_open_the_game() {
        for u in [
            "https://en.wikipedia.org/wiki/Music",
            "HTTP://www.wikipedia.org:443/a?q=1#c",
            "https://www.wikipedia.org./",
        ] {
            assert!(fallback_for(u, false, false, || Connectivity::Offline));
            assert!(!fallback_for(u, false, false, || Connectivity::Online));
            assert!(!fallback_for(u, false, false, || Connectivity::Unknown));
            assert!(!fallback_for(u, true, false, || panic!(
                "content link must not query OS"
            )));
            assert!(!fallback_for(u, false, true, || panic!(
                "standalone must not query OS"
            )));
        }
        for u in [
            "notes.html",
            "katakage://tictactoe",
            "katakage:newtab",
            "file:///notes",
            "https://localhost/a",
            "https://127.0.0.1/a",
            "https://[::1]/a",
            "https://router.local/",
            "https://u@wikipedia.org/",
            "ftp://wikipedia.org/",
            "https://wiki..org/",
            "https://-test.org",
            "https://bad.org:111111/",
            "https://bad.org:0",
            "https://host.test",
            "https://no space.org",
            "https://bad.org\\path",
        ] {
            assert!(!fallback_for(u, false, false, || panic!(
                "invalid/local address must not query OS: {u}"
            )));
        }
    }
    #[cfg(target_os = "windows")]
    #[test]
    fn ambiguous_windows_signals_never_turn_into_a_fake_network_failure() {
        assert_eq!(windows_hint(0, 1), Connectivity::Offline);
        assert_eq!(windows_hint(0, 3), Connectivity::Online);
        for n in [0, 2, 4, 5, 6] {
            assert_eq!(windows_hint(0, n), Connectivity::Unknown);
        }
        assert_eq!(windows_hint(5, 1), Connectivity::Unknown);
    }
}
