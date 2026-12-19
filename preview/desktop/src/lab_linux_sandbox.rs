//! OS boundary for one single-threaded Linux child, before input is interpreted.
//! No path rule is added. Only anonymous private IPC and, for transport, one
//! TCP destination port survive. Landlock checks a port, not an IP address;
//! the transport still pins the approved endpoint to IPv4 loopback.
use std::{
    fs::File,
    io,
    mem::size_of,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
};

const MIN_ABI: u32 = 6;
const CREATE_VERSION: libc::c_uint = 1;
const RULE_NET_PORT: libc::c_uint = 2;
const CONNECT_TCP: u64 = 1 << 1;

#[repr(C)]
struct Ruleset {
    files: u64,
    network: u64,
    scope: u64,
}
impl Ruleset {
    fn deny_by_default(abi: u32) -> Self {
        Self {
            // All filesystem rights through IOCTL_DEV (ABI 5) and, when
            // supported, connection to pathname Unix sockets (ABI 9).
            files: (1 << 16) - 1 | if abi >= 9 { 1 << 16 } else { 0 },
            // TCP bind/connect; if supported, also UDP bind/connect/send.
            network: 0b0011 | if abi >= 10 { 0b1100 } else { 0 },
            // Abstract Unix socket and signal scopes available since ABI 6.
            scope: 0b11,
        }
    }
}
#[repr(C)]
struct TcpPort {
    access: u64,
    port: u64,
}

// These are direct Linux UAPI calls. All pointed-to objects are initialized C
// layouts, used synchronously by the kernel, with no escaping references.
fn sys_result(result: libc::c_long) -> io::Result<libc::c_long> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

pub(super) fn abi() -> io::Result<u32> {
    let v = sys_result(unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<Ruleset>(),
            0usize,
            CREATE_VERSION,
        )
    })? as u32;
    if v < MIN_ABI {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "The Linux HTTPS lab needs Landlock ABI 6 or newer.",
        ));
    }
    Ok(v)
}

// Only call at a dedicated child entry point, before opening anything or
// spawning a thread. Do not retain arbitrary descriptors from the launcher.
pub(super) fn close_extra_handles() -> io::Result<()> {
    sys_result(unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32) })?;
    Ok(())
}

pub(super) fn restrict_worker_only(port: Option<u16>) -> io::Result<u32> {
    let abi = abi()?;
    if port.is_some_and(|p| p < 1024) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid fixture port",
        ));
    }
    let rules = Ruleset::deny_by_default(abi);
    let fd = sys_result(unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &rules,
            size_of::<Ruleset>(),
            0u32,
        )
    })?;
    // The syscall returns a fresh owned descriptor on success.
    let fd = unsafe { OwnedFd::from_raw_fd(fd as libc::c_int) };
    if let Some(port) = port {
        let rule = TcpPort {
            access: CONNECT_TCP,
            port: u64::from(port),
        };
        sys_result(unsafe {
            libc::syscall(
                libc::SYS_landlock_add_rule,
                fd.as_raw_fd(),
                RULE_NET_PORT,
                &rule,
                0u32,
            )
        })?;
    }
    // Monotonic changes to this child only. Descendant threads inherit them.
    sys_result(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }.into())?;
    sys_result(unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) }.into())?;
    sys_result(unsafe { libc::syscall(libc::SYS_landlock_restrict_self, fd.as_raw_fd(), 0u32) })?;
    let no_privileges =
        sys_result(unsafe { libc::prctl(libc::PR_GET_NO_NEW_PRIVS, 0, 0, 0, 0) }.into())?;
    if no_privileges != 1 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "no_new_privs not enforced",
        ));
    }
    Ok(abi)
}

pub(super) fn require_denied<T>(result: io::Result<T>) -> io::Result<()> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(()),
        _ => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Expected an OS permission denial.",
        )),
    }
}

// Real-process bootstrap guard, not a simulator. The same readable ordinary
// path must become unreadable once restrictions have been applied. No bytes
// from it are read and no arbitrary test path crosses the private pipe.
pub(super) fn lock_down_transport(port: u16) -> io::Result<u32> {
    let own_exe = std::env::current_exe()?;
    drop(File::open(&own_exe)?);
    let abi = restrict_worker_only(Some(port))?;
    require_denied(File::open(&own_exe))?;
    Ok(abi)
}

pub(super) fn owned_policy_probe(
    sentinel: &std::path::Path,
    allowed: u16,
    denied: u16,
    transport: bool,
) -> io::Result<()> {
    use std::{
        net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
        time::Duration,
    };
    if !sentinel.is_absolute() || allowed < 1024 || denied < 1024 || allowed == denied {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid owned probe",
        ));
    }
    close_extra_handles()?;
    // Verify the ordinary policy permits the controlled input before adding
    // the boundary. Never read or log its contents, even in this test mode.
    drop(File::open(sentinel)?);
    drop(File::options().write(true).open(sentinel)?);
    let abi = restrict_worker_only(transport.then_some(allowed))?;
    require_denied(File::open(sentinel))?;
    require_denied(File::options().write(true).open(sentinel))?;
    require_denied(std::fs::read_dir(sentinel.parent().unwrap()))?;
    require_denied(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)))?;
    let connect = |p| {
        TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, p)),
            Duration::from_secs(2),
        )
    };
    if transport {
        drop(connect(allowed)?);
    } else {
        require_denied(connect(allowed))?;
    }
    require_denied(connect(denied))?;
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                require_denied(File::open(sentinel))?;
                require_denied(connect(denied))
            })
            .join()
            .map_err(|_| io::Error::other("owned probe thread failed"))?
    })?;
    println!(
        "{{\"landlock_abi\":{abi},\"private_read_denied\":true,\"private_write_denied\":true,\"directory_listing_denied\":true,\"tcp_bind_denied\":true,\"other_fixture_port_denied\":true,\"allowed_fixture_port_connected\":{transport},\"denial_inherited_by_thread\":true}}"
    );
    Ok(())
}
