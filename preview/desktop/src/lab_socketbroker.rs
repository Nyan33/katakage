//! The isolated Linux transport cannot create sockets or call connect.
//! Only the trusted launcher can open one predeclared IPv4 loopback endpoint;
//! the private channel carries a fixed verb and one already-connected stream.
use nix::sys::socket::{recvmsg, sendmsg, ControlMessage, ControlMessageOwned, MsgFlags};
use std::{
    io::{self, IoSlice, IoSliceMut, Read, Write},
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpStream},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{net::UnixStream, process::CommandExt},
    },
    process::Command,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub(super) const CHILD_FD: libc::c_int = 73;
const LIMIT: usize = 512;
const CONNECT: u8 = b'C';
const CONNECTED: u8 = b'S';
const TIMEOUT: u8 = b'T';
const FAILED: u8 = b'E';
const CONNECT_WAIT: Duration = Duration::from_secs(2);

fn allowed(port: u16) -> io::Result<SocketAddr> {
    if port < 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid loopback endpoint",
        ));
    }
    Ok(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
}

pub(super) struct Unlaunched {
    parent: UnixStream,
    child: UnixStream,
    endpoint: SocketAddr,
}
impl Unlaunched {
    pub(super) fn attach(command: &mut Command, port: u16) -> io::Result<Self> {
        let endpoint = allowed(port)?;
        let (parent, child) = UnixStream::pair()?;
        let fd = child.as_raw_fd();
        // Pre-exec runs between fork and exec. Only async-signal-safe syscalls
        // are used; the parent keeps the source descriptor alive until spawn.
        unsafe {
            command.pre_exec(move || {
                if fd != CHILD_FD && libc::dup2(fd, CHILD_FD) < 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::fcntl(CHILD_FD, libc::F_SETFD, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok(Self {
            parent,
            child,
            endpoint,
        })
    }

    pub(super) fn start(self) -> io::Result<Lease> {
        let Self {
            parent,
            child,
            endpoint,
        } = self;
        drop(child);
        let stop = parent.try_clone()?;
        let issued = Arc::new(AtomicUsize::new(0));
        let counter = issued.clone();
        let task = thread::Builder::new()
            .name("katakage-exact-endpoint-broker".into())
            .spawn(move || {
                // All errors terminate the single private capability.
                let _ = serve(parent, endpoint, &counter);
            })?;
        Ok(Lease {
            stop,
            issued,
            task: Some(task),
        })
    }
}

pub(super) struct Lease {
    stop: UnixStream,
    issued: Arc<AtomicUsize>,
    task: Option<JoinHandle<()>>,
}
impl Lease {
    pub(super) fn issued(&self) -> usize {
        self.issued.load(Ordering::Acquire)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = self.stop.shutdown(Shutdown::Both);
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

fn serve(mut wire: UnixStream, endpoint: SocketAddr, issued: &AtomicUsize) -> io::Result<()> {
    for _ in 0..LIMIT {
        let mut verb = [0];
        wire.read_exact(&mut verb)?;
        if verb[0] != CONNECT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unknown endpoint broker verb",
            ));
        }
        match TcpStream::connect_timeout(&endpoint, CONNECT_WAIT) {
            Ok(stream) => {
                if stream.peer_addr()? != endpoint {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "incorrect connected endpoint",
                    ));
                }
                stream.set_nonblocking(true)?;
                let sid = [stream.as_raw_fd()];
                let msg = [ControlMessage::ScmRights(&sid)];
                let out = [CONNECTED];
                let wrote = sendmsg::<()>(
                    wire.as_raw_fd(),
                    &[IoSlice::new(&out)],
                    &msg,
                    MsgFlags::MSG_NOSIGNAL,
                    None,
                )
                .map_err(io::Error::from)?;
                if wrote != out.len() {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "incomplete endpoint receipt",
                    ));
                }
                issued.fetch_add(1, Ordering::Release);
            }
            Err(e) if e.kind() == io::ErrorKind::TimedOut => wire.write_all(&[TIMEOUT])?,
            Err(_) => wire.write_all(&[FAILED])?,
        }
    }
    Ok(())
}

pub(super) fn owned_probe_port(port: u16) -> Result<(), String> {
    let binary = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut launch = Command::new(binary);
    launch
        .arg("--https-linux-broker-child-probe")
        .arg(port.to_string())
        .env_clear()
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let broker = Unlaunched::attach(&mut launch, port).map_err(|e| e.to_string())?;
    let mut child = launch.spawn().map_err(|e| e.to_string())?;
    let lease = match broker.start() {
        Ok(lease) => lease,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(e.to_string());
        }
    };
    let result = child.wait_with_output().map_err(|e| e.to_string())?;
    if !result.status.success()
        || lease.issued() != 1
        || result.stdout != b"blocked-direct-connect-and-used-broker\n"
    {
        return Err("The restricted endpoint test failed closed.".into());
    }
    println!("{{\"direct_network_denied_by_kernel\":true,\"exact_endpoint_capability_issued\":1,\"broker_child_reaped\":true}}");
    Ok(())
}

pub(super) fn owned_probe_child(port: u16) -> io::Result<()> {
    use super::lab_linux_sandbox as policy;
    policy::close_except_broker()?;
    let client = Client::open_in_worker(port)?;
    let own_exe = std::env::current_exe()?;
    drop(std::fs::File::open(&own_exe)?);
    policy::restrict_worker_only(&[])?;
    policy::filter_brokered_transport()?;
    policy::require_denied(std::fs::File::open(own_exe))?;
    policy::require_denied(TcpStream::connect_timeout(
        &client.exact_endpoint(),
        CONNECT_WAIT,
    ))?;
    drop(client.dial()?);
    println!("blocked-direct-connect-and-used-broker");
    Ok(())
}

pub(super) struct Client {
    wire: Mutex<UnixStream>,
    endpoint: SocketAddr,
}
impl Client {
    /// Called only from the dedicated child entry with its one inherited socket.
    pub(super) fn open_in_worker(port: u16) -> io::Result<Self> {
        let endpoint = allowed(port)?;
        if unsafe { libc::fcntl(CHILD_FD, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // The parent installed exactly this descriptor before exec, and the
        // dedicated child owns and closes it from this point forward.
        let fd = unsafe { OwnedFd::from_raw_fd(CHILD_FD) };
        let wire = UnixStream::from(fd);
        wire.peer_addr()?;
        wire.set_read_timeout(Some(CONNECT_WAIT + Duration::from_secs(1)))?;
        wire.set_write_timeout(Some(CONNECT_WAIT))?;
        Ok(Self {
            wire: Mutex::new(wire),
            endpoint,
        })
    }

    pub(super) fn exact_endpoint(&self) -> SocketAddr {
        self.endpoint
    }
    pub(super) fn dial(&self) -> io::Result<TcpStream> {
        let mut wire = self
            .wire
            .lock()
            .map_err(|_| io::Error::other("endpoint channel stopped"))?;
        wire.write_all(&[CONNECT])?;
        let mut byte = [0];
        let mut ancillary = nix::cmsg_space!([libc::c_int; 1]);
        let mut chunks = [IoSliceMut::new(&mut byte)];
        let msg = recvmsg::<()>(
            wire.as_raw_fd(),
            &mut chunks,
            Some(&mut ancillary),
            MsgFlags::MSG_CMSG_CLOEXEC,
        )
        .map_err(io::Error::from)?;
        let mut files = Vec::new();
        for cmsg in msg.cmsgs().map_err(io::Error::from)? {
            if let ControlMessageOwned::ScmRights(raw) = cmsg {
                for fd in raw {
                    // A rights message transfers fresh descriptors to this
                    // process; wrap every one even for a rejected receipt.
                    files.push(unsafe { OwnedFd::from_raw_fd(fd) });
                }
            }
        }
        if msg
            .flags
            .intersects(MsgFlags::MSG_TRUNC | MsgFlags::MSG_CTRUNC)
            || msg.bytes != 1
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid endpoint receipt",
            ));
        }
        match (byte[0], files.len()) {
            (CONNECTED, 1) => {
                let stream = TcpStream::from(files.pop().unwrap());
                if stream.peer_addr()? != self.endpoint {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "endpoint mismatch",
                    ));
                }
                Ok(stream)
            }
            (TIMEOUT, 0) => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "allowed endpoint timed out",
            )),
            (FAILED, 0) => Err(io::Error::new(
                io::ErrorKind::ConnectionRefused,
                "allowed endpoint not available",
            )),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid endpoint capability",
            )),
        }
    }
}
