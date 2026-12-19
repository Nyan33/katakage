//! OS boundary for one single-threaded Linux child, before input is interpreted.
//! No path rule is added. Only anonymous private IPC and, for transport, one
//! TCP destination port (plus a separate optional DNS fixture port) survive. Landlock checks a port, not an IP address;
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

pub(super) fn restrict_worker_only(ports: &[u16]) -> io::Result<u32> {
    let abi = abi()?;
    if ports.len() > 2
        || ports.iter().any(|&p| p < 1024)
        || (ports.len() == 2 && ports[0] == ports[1])
    {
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
    for &port in ports {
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
pub(super) fn lock_down_transport(port: u16, dns_port: Option<u16>) -> io::Result<u32> {
    let own_exe = std::env::current_exe()?;
    drop(File::open(&own_exe)?);
    let all = [port, dns_port.unwrap_or_default()];
    let abi = restrict_worker_only(&all[..1 + usize::from(dns_port.is_some())])?;
    require_denied(File::open(&own_exe))?;
    Ok(abi)
}

/// A stricter profile for the single-shot renderer. The empty Landlock
/// allowlist denies path reads/writes; the seccomp allowlist additionally
/// removes socket creation (including UDP/Unix), new processes, and all
/// unneeded kernel services. The renderer uses built-in fonts only.
pub(super) fn restrict_renderer_only() -> io::Result<u32> {
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
        SeccompRule, TargetArch,
    };
    use std::collections::BTreeMap;

    let fail = |e| io::Error::other(format!("Cannot build renderer policy: {e}"));
    let arch: TargetArch = std::env::consts::ARCH
        .try_into()
        .map_err(|e: seccompiler::BackendError| fail(e.to_string()))?;
    let exact = |index, value| {
        SeccompCondition::new(index, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, value)
            .map_err(|e| fail(e.to_string()))
    };
    let masked = |index, mask, value| {
        SeccompCondition::new(
            index,
            SeccompCmpArgLen::Dword,
            SeccompCmpOp::MaskedEq(mask),
            value,
        )
        .map_err(|e| fail(e.to_string()))
    };
    let one_arg = |constraint| SeccompRule::new(vec![constraint]).map_err(|e| fail(e.to_string()));
    let mut rules = BTreeMap::new();
    rules.insert(libc::SYS_read, vec![one_arg(exact(0, 0)?)?]);
    rules.insert(
        libc::SYS_getrusage,
        vec![one_arg(exact(0, libc::RUSAGE_SELF as u64)?)?],
    );
    rules.insert(
        libc::SYS_write,
        vec![one_arg(exact(0, 1)?)?, one_arg(exact(0, 2)?)?],
    );
    rules.insert(
        libc::SYS_mmap,
        vec![SeccompRule::new(vec![
            masked(3, libc::MAP_ANONYMOUS as u64, libc::MAP_ANONYMOUS as u64)?,
            masked(2, libc::PROT_EXEC as u64, 0)?,
        ])
        .map_err(|e| fail(e.to_string()))?],
    );
    rules.insert(
        libc::SYS_mprotect,
        vec![one_arg(masked(2, libc::PROT_EXEC as u64, 0)?)?],
    );
    for syscall in [
        libc::SYS_brk,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_futex,
        libc::SYS_sched_yield,
        libc::SYS_clock_gettime,
        libc::SYS_getrandom,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_close,
    ] {
        rules.insert(syscall, Vec::new());
    }
    let inherited_cap = |which, cap| -> io::Result<()> {
        let mut existing = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        sys_result(unsafe { libc::getrlimit(which, &mut existing) }.into())?;
        // Never increase an already tighter limit.
        existing.rlim_cur = existing.rlim_cur.min(cap);
        sys_result(unsafe { libc::setrlimit(which, &existing) }.into())?;
        Ok(())
    };
    inherited_cap(libc::RLIMIT_AS, 640 * 1024 * 1024)?;
    inherited_cap(libc::RLIMIT_CORE, 0)?;
    inherited_cap(libc::RLIMIT_FSIZE, 0)?;
    let abi = restrict_worker_only(&[])?;
    let policy: BpfProgram = SeccompFilter::new(
        rules,
        SeccompAction::Errno(libc::EPERM as u32),
        SeccompAction::Allow,
        arch,
    )
    .map_err(|e| fail(e.to_string()))?
    .try_into()
    .map_err(|e: seccompiler::BackendError| fail(e.to_string()))?;
    seccompiler::apply_filter(&policy)
        .map_err(|e| io::Error::other(format!("Cannot apply renderer policy: {e}")))?;
    Ok(abi)
}

pub(super) fn close_except_broker() -> io::Result<()> {
    let fd = super::lab_socketbroker::CHILD_FD as u32;
    sys_result(unsafe { libc::syscall(libc::SYS_close_range, 3u32, fd - 1, 0u32) })?;
    sys_result(unsafe { libc::syscall(libc::SYS_close_range, fd + 1, u32::MAX, 0u32) })?;
    Ok(())
}

/// Apply after the runtime and private pipe reader exist, before reading any
/// network data. The existing TCP and anonymous IPC descriptors support I/O,
/// but the process cannot create any socket, dial, bind, or launch a process.
pub(super) fn filter_brokered_transport() -> io::Result<()> {
    use seccompiler::{
        BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
        SeccompRule, TargetArch,
    };
    use std::collections::BTreeMap;

    let fail = |e| io::Error::other(format!("Cannot build transport policy: {e}"));
    let arch: TargetArch = std::env::consts::ARCH
        .try_into()
        .map_err(|e: seccompiler::BackendError| fail(e.to_string()))?;
    let mut rules = BTreeMap::new();
    for syscall in [
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_readv,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_brk,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_futex,
        libc::SYS_sched_yield,
        libc::SYS_clock_gettime,
        libc::SYS_getrandom,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_epoll_ctl,
        libc::SYS_epoll_pwait,
        libc::SYS_getsockname,
        libc::SYS_getpeername,
        libc::SYS_getsockopt,
        libc::SYS_shutdown,
        libc::SYS_sched_getaffinity,
    ] {
        rules.insert(syscall, Vec::new());
    }
    #[cfg(target_arch = "x86_64")]
    rules.insert(libc::SYS_epoll_wait, Vec::new());
    let allow = |conditions| SeccompRule::new(conditions).map_err(|e| fail(e.to_string()));
    let exact = |index, value| {
        SeccompCondition::new(index, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, value)
            .map_err(|e| fail(e.to_string()))
    };
    let masked = |index, mask, value| {
        SeccompCondition::new(
            index,
            SeccompCmpArgLen::Dword,
            SeccompCmpOp::MaskedEq(mask),
            value,
        )
        .map_err(|e| fail(e.to_string()))
    };
    let null = |index| {
        SeccompCondition::new(index, SeccompCmpArgLen::Qword, SeccompCmpOp::Eq, 0)
            .map_err(|e| fail(e.to_string()))
    };
    let fd = super::lab_socketbroker::CHILD_FD as u64;
    rules.insert(libc::SYS_recvmsg, vec![allow(vec![exact(0, fd)?])?]);
    // The transport can only receive capabilities. Never allow SCM_RIGHTS in
    // the opposite direction. Ordinary connected-stream I/O sends no address.
    rules.insert(libc::SYS_sendto, vec![allow(vec![null(4)?, exact(5, 0)?])?]);
    rules.insert(libc::SYS_recvfrom, vec![allow(vec![null(4)?, null(5)?])?]);
    rules.insert(
        libc::SYS_fcntl,
        vec![
            allow(vec![exact(1, libc::F_GETFD as u64)?])?,
            allow(vec![exact(1, libc::F_GETFL as u64)?])?,
        ],
    );
    rules.insert(
        libc::SYS_mmap,
        vec![allow(vec![
            masked(3, libc::MAP_ANONYMOUS as u64, libc::MAP_ANONYMOUS as u64)?,
            masked(2, libc::PROT_EXEC as u64, 0)?,
        ])?],
    );
    rules.insert(
        libc::SYS_mprotect,
        vec![allow(vec![masked(2, libc::PROT_EXEC as u64, 0)?])?],
    );
    let program: BpfProgram = SeccompFilter::new(
        rules,
        SeccompAction::Errno(libc::EPERM as u32),
        SeccompAction::Allow,
        arch,
    )
    .map_err(|e| fail(e.to_string()))?
    .try_into()
    .map_err(|e: seccompiler::BackendError| fail(e.to_string()))?;
    seccompiler::apply_filter_all_threads(&program)
        .map_err(|e| io::Error::other(format!("Cannot synchronize transport policy: {e}")))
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
    let abi = if transport {
        restrict_worker_only(std::slice::from_ref(&allowed))?
    } else {
        restrict_renderer_only()?
    };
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
    if transport {
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    require_denied(File::open(sentinel))?;
                    require_denied(connect(denied))
                })
                .join()
                .map_err(|_| io::Error::other("owned probe thread failed"))?
        })?;
    } else {
        require_denied(std::thread::Builder::new().spawn(|| {}))?;
        require_denied(std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)))?;
    }
    let renderer = !transport;
    println!(
        "{{\"landlock_abi\":{abi},\"private_read_denied\":true,\"private_write_denied\":true,\"directory_listing_denied\":true,\"tcp_bind_denied\":true,\"other_fixture_port_denied\":true,\"allowed_fixture_port_connected\":{transport},\"denial_inherited_by_thread\":{transport},\"new_thread_denied\":{renderer},\"udp_denied\":{renderer}}}"
    );
    Ok(())
}
