//! Separate process for the controlled network service. On Linux, startup
//! requires the dedicated Landlock policy. No platform enables public routing.
use super::{
    lab_dns,
    lab_ipc::{self as wire, Command as Job},
    lab_transport::{Article, Error, Failure, Origin, Packet, Partition, TransportPool},
};
use std::{
    io::{self, BufReader, BufWriter},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use url::Url;

const HANDSHAKE_LIMIT: Duration = Duration::from_secs(5);
const RESPONSE_LIMIT: Duration = Duration::from_secs(16);
const CANCEL_POLL: Duration = Duration::from_millis(12);
#[cfg(target_os = "linux")]
const BROKERED_FLAG: u32 = 1 << 31;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Portable,
    #[cfg(target_os = "linux")]
    Brokered,
}

#[derive(serde::Serialize)]
pub(crate) struct ProcessMemory {
    rss_bytes: usize,
    peak_rss_bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    private_commit_bytes: Option<usize>,
}

pub(super) struct TransportProcess {
    child: Child,
    input: Option<BufWriter<ChildStdin>>,
    output: Option<Receiver<Vec<u8>>>,
    reader: Option<JoinHandle<()>>,
    origin: Origin,
    mode: Mode,
    #[cfg(target_os = "linux")]
    broker: Option<super::lab_socketbroker::Lease>,
    id: u64,
}
impl TransportProcess {
    pub(super) fn spawn(origin: Origin, ca: &[u8]) -> Result<Self, String> {
        Self::spawn_lane(origin, ca, Mode::Portable)
    }
    #[cfg(target_os = "linux")]
    pub(super) fn spawn_brokered(origin: Origin, ca: &[u8]) -> Result<Self, String> {
        Self::spawn_lane(origin, ca, Mode::Brokered)
    }
    fn spawn_lane(origin: Origin, ca: &[u8], mode: Mode) -> Result<Self, String> {
        #[cfg(target_os = "linux")]
        let expected_sandbox = super::lab_linux_sandbox::abi().map_err(|e| {
            format!("The Linux HTTPS test transport stays closed without Landlock ABI 6: {e}")
        })?;
        #[cfg(target_os = "linux")]
        let expected_sandbox = expected_sandbox
            | if mode == Mode::Brokered {
                BROKERED_FLAG
            } else {
                0
            };
        #[cfg(not(target_os = "linux"))]
        let expected_sandbox = 0;
        let executable = std::env::current_exe().map_err(|_| "Cannot locate the test browser.")?;
        let mut command = Command::new(&executable);
        if let Some(basedir) = executable.parent() {
            command.current_dir(basedir);
        }
        let entry = match mode {
            Mode::Portable => "--https-fixture-transport",
            #[cfg(target_os = "linux")]
            Mode::Brokered => "--https-fixture-brokered-transport",
        };
        command
            .arg(entry)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
            if let Some(root) = std::env::var_os("SystemRoot") {
                command.env("SystemRoot", root);
            }
        }
        #[cfg(target_os = "linux")]
        let unlaunched = if mode == Mode::Brokered {
            if origin.dns_port().is_some() {
                return Err(
                    "The fixed endpoint browser cannot enable the separate DNS fixture.".into(),
                );
            }
            Some(
                super::lab_socketbroker::Unlaunched::attach(&mut command, origin.port())
                    .map_err(|_| "Cannot prepare the private endpoint channel.")?,
            )
        } else {
            None
        };
        let mut child = command
            .spawn()
            .map_err(|_| "Cannot start the HTTPS fixture process.")?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Cannot attach private pipes to the HTTPS fixture process.".into());
        };
        #[cfg(target_os = "linux")]
        let broker = match unlaunched.map(|v| v.start()).transpose() {
            Ok(broker) => broker,
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Cannot start the fixed endpoint broker.".into());
            }
        };
        let mut p = Self {
            child,
            input: Some(BufWriter::new(stdin)),
            output: None,
            reader: None,
            origin,
            mode,
            #[cfg(target_os = "linux")]
            broker,
            id: 0,
        };
        // At most one data frame can be buffered while the broker is preparing
        // a result. The receiver is dropped before joining this thread.
        let (tx, rx) = mpsc::sync_channel(1);
        p.output = Some(rx);
        p.reader = Some(
            thread::Builder::new()
                .name("katakage-https-read-pipe".into())
                .spawn(move || {
                    let mut in_pipe = BufReader::new(stdout);
                    while let Ok(Some(message)) = wire::read_frame(&mut in_pipe, wire::RECEIPT_CAP)
                    {
                        if tx.send(message).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|_| "Cannot read the HTTPS fixture process pipe.")?,
        );
        p.write(&wire::hello(origin, ca))
            .map_err(|_| "Cannot initialize the HTTPS fixture process.")?;
        let ready = p
            .output
            .as_ref()
            .unwrap()
            .recv_timeout(HANDSHAKE_LIMIT)
            .map_err(|_| {
                "The HTTPS fixture process could not initialize with the supplied test CA."
            })?;
        wire::parse_ready(&ready, p.child.id(), expected_sandbox)
            .map_err(|_| "The HTTPS fixture process gave an invalid startup receipt.")?;
        Ok(p)
    }
    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        wire::write_frame(
            self.input.as_mut().ok_or_else(wire::invalid)?,
            data,
            wire::COMMAND_CAP,
        )
    }
    pub(super) fn origin(&self) -> Origin {
        self.origin
    }

    pub(super) fn sample_memory(&self) -> Option<ProcessMemory> {
        #[cfg(windows)]
        {
            use std::{mem::size_of, os::windows::io::AsRawHandle};
            use windows_sys::Win32::System::ProcessStatus::{
                K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
            };
            let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let mut counters = PROCESS_MEMORY_COUNTERS_EX {
                cb: size,
                ..Default::default()
            };
            // The handle is borrowed directly from the process we launched and
            // this method cannot outlive that Child. No PID lookup or enumeration.
            let ok = unsafe {
                K32GetProcessMemoryInfo(
                    self.child.as_raw_handle(),
                    (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                    size,
                ) != 0
            };
            ok.then_some(ProcessMemory {
                rss_bytes: counters.WorkingSetSize,
                peak_rss_bytes: counters.PeakWorkingSetSize,
                private_commit_bytes: Some(counters.PrivateUsage),
            })
        }
        #[cfg(target_os = "linux")]
        {
            // This guard only owns the exact direct child. Once it is reaped
            // the pipes are gone and that numeric PID is not used again.
            self.output.as_ref()?;
            let stat = std::fs::read_to_string(format!("/proc/{}/status", self.child.id())).ok()?;
            let field = |key| {
                stat.lines()
                    .find_map(|line| line.strip_prefix(key))
                    .and_then(|value| value.split_ascii_whitespace().next())
                    .and_then(|kb| kb.parse::<usize>().ok())
                    .and_then(|kb| kb.checked_mul(1024))
            };
            Some(ProcessMemory {
                rss_bytes: field("VmRSS:")?,
                peak_rss_bytes: field("VmHWM:")?,
                private_commit_bytes: None,
            })
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        None
    }

    fn load_packet(
        &mut self,
        target: Url,
        partition: Partition,
        canceled: &AtomicBool,
    ) -> Result<Packet, Failure> {
        let fail = |reason| Failure {
            reason,
            at: target.clone(),
        };
        if canceled.load(Ordering::Acquire) {
            return Err(fail(Error::Superseded));
        }
        let id = self
            .id
            .checked_add(1)
            .ok_or_else(|| fail(Error::WorkerUnavailable))?;
        self.id = id;
        self.write(&Job::Read(id, partition, target.clone()).encode())
            .map_err(|_| fail(Error::WorkerUnavailable))?;
        let end = Instant::now() + RESPONSE_LIMIT;
        loop {
            if canceled.load(Ordering::Acquire) {
                let _ = self.write(&Job::Cancel(id).encode());
                return Err(fail(Error::Superseded));
            }
            if Instant::now() >= end {
                // Both the transport request and this broker have independent
                // deadlines. A hung child never serves the next tab.
                self.stop();
                return Err(fail(Error::WorkerUnavailable));
            }
            let Some(rx) = &self.output else {
                return Err(fail(Error::WorkerUnavailable));
            };
            match rx.recv_timeout(CANCEL_POLL) {
                Ok(receipt) => match wire::parse_reply(&receipt, id, self.origin) {
                    Ok(None) => continue,
                    Ok(Some(result)) => {
                        let expected_dns = lab_dns::allowed_probe(self.origin, &target);
                        let invalid_category = match &result {
                            Ok(_) => expected_dns,
                            Err(f) => {
                                lab_dns::allowed_probe(self.origin, &f.at) != expected_dns
                                    || (expected_dns && f.at != target)
                            }
                        };
                        if invalid_category {
                            self.stop();
                            return Err(fail(Error::WorkerUnavailable));
                        }
                        if canceled.load(Ordering::Acquire) {
                            return Err(fail(Error::Superseded));
                        }
                        return result;
                    }
                    Err(_) => {
                        self.stop();
                        return Err(fail(Error::WorkerUnavailable));
                    }
                },
                Err(RecvTimeoutError::Disconnected) => return Err(fail(Error::WorkerUnavailable)),
                Err(RecvTimeoutError::Timeout) => continue,
            }
        }
    }
    pub(super) fn stop(&mut self) -> bool {
        self.input.take();
        self.output.take();
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
        }
        let reaped = self.child.wait().is_ok();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        #[cfg(target_os = "linux")]
        self.broker.take();
        reaped
    }
}
impl Drop for TransportProcess {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// A normal browser action may replace a lost test service, but a failed
/// request is never replayed automatically. Trust bytes and allowed address
/// remain immutable for this entire browser session.
pub(super) struct TransportLifecycle {
    origin: Origin,
    mode: Mode,
    ca: Arc<[u8]>,
    current: Option<TransportProcess>,
    restarts_left: u8,
    generation: u32,
    all_reaped: bool,
}
impl TransportLifecycle {
    pub(super) fn new(process: TransportProcess, ca: Arc<[u8]>) -> Self {
        Self {
            origin: process.origin(),
            mode: process.mode,
            ca,
            current: Some(process),
            restarts_left: 2,
            generation: 1,
            all_reaped: true,
        }
    }
    pub(super) fn load(
        &mut self,
        target: Url,
        partition: Partition,
        canceled: &AtomicBool,
    ) -> Result<Article, Failure> {
        let packet = self.load_packet(target, partition, canceled)?;
        let at = packet.url.clone();
        let article = packet.mount(self.origin).map_err(|reason| Failure {
            reason,
            at: at.clone(),
        })?;
        if canceled.load(Ordering::Acquire) {
            return Err(Failure {
                reason: Error::Superseded,
                at,
            });
        }
        Ok(article)
    }
    pub(super) fn load_packet(
        &mut self,
        target: Url,
        partition: Partition,
        canceled: &AtomicBool,
    ) -> Result<Packet, Failure> {
        let failure = |reason| Failure {
            reason,
            at: target.clone(),
        };
        if canceled.load(Ordering::Acquire) {
            return Err(failure(Error::Superseded));
        }
        if self.current.is_none() {
            if self.restarts_left == 0 {
                return Err(failure(Error::WorkerStopped));
            }
            self.restarts_left -= 1;
            let made =
                TransportProcess::spawn_lane(self.origin, &self.ca, self.mode).map_err(|_| {
                    failure(if self.restarts_left == 0 {
                        Error::WorkerStopped
                    } else {
                        Error::WorkerUnavailable
                    })
                })?;
            self.current = Some(made);
            self.generation = self.generation.saturating_add(1);
        }
        let current = self.current.as_mut().expect("assigned network process");
        let done = current.load_packet(target, partition, canceled);
        if done
            .as_ref()
            .is_err_and(|e| e.reason == Error::WorkerUnavailable)
        {
            self.all_reaped &= self.current.take().is_some_and(|mut ended| ended.stop());
            if self.restarts_left == 0 {
                return done.map_err(|f| Failure {
                    reason: Error::WorkerStopped,
                    at: f.at,
                });
            }
        }
        done
    }
    pub(super) fn memory(&self) -> Option<ProcessMemory> {
        self.current.as_ref()?.sample_memory()
    }
    pub(super) fn stop(&mut self) -> bool {
        if let Some(mut current) = self.current.take() {
            self.all_reaped &= current.stop();
        }
        self.all_reaped
    }
    // Called only by the owned acceptance driver; there is no URL or UI
    // action for it. Never looks up or affects an unrelated process.
    pub(super) fn retire_for_fixture(&mut self) -> Option<u32> {
        let current = self.current.as_mut()?;
        self.all_reaped &= current.stop();
        self.all_reaped.then_some(self.generation)
    }
    pub(super) fn generation(&self) -> u32 {
        self.generation
    }
}

pub(super) fn run_worker() -> io::Result<()> {
    run_lane(Mode::Portable)
}
#[cfg(target_os = "linux")]
pub(super) fn run_brokered_worker() -> io::Result<()> {
    run_lane(Mode::Brokered)
}
fn run_lane(mode: Mode) -> io::Result<()> {
    #[cfg(not(target_os = "linux"))]
    let _ = mode;
    #[cfg(target_os = "linux")]
    match mode {
        Mode::Portable => super::lab_linux_sandbox::close_extra_handles()?,
        Mode::Brokered => super::lab_linux_sandbox::close_except_broker()?,
    }
    // Bootstrap sends only ephemeral trust bytes and one known port. It never
    // passes the CA path, browsing profile, or any user's local fixture path.
    let mut input = BufReader::new(io::stdin());
    let hello = wire::read_frame(&mut input, wire::COMMAND_CAP)?.ok_or_else(wire::invalid)?;
    let (origin, ca) = wire::parse_hello(&hello)?;
    #[cfg(target_os = "linux")]
    let (mut pool, sandbox_abi, before) = match mode {
        Mode::Portable => {
            let abi =
                super::lab_linux_sandbox::lock_down_transport(origin.port(), origin.dns_port())?;
            (
                TransportPool::new(origin, ca).map_err(|_| wire::invalid())?,
                abi,
                None,
            )
        }
        Mode::Brokered => {
            if origin.dns_port().is_some() {
                return Err(wire::invalid());
            }
            let own = std::env::current_exe()?;
            drop(std::fs::File::open(&own)?);
            let wire = super::lab_socketbroker::Client::open_in_worker(origin.port())?;
            let endpoint = wire.exact_endpoint();
            let abi = super::lab_linux_sandbox::restrict_worker_only(&[])?;
            let pool = TransportPool::new_brokered(origin, ca, wire)
                .map_err(|_| super::lab_ipc::invalid())?;
            (pool, abi, Some((own, endpoint)))
        }
    };
    #[cfg(not(target_os = "linux"))]
    let (mut pool, sandbox_abi) = (
        TransportPool::new(origin, ca).map_err(|_| wire::invalid())?,
        0,
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    // Use a standard reader thread for portable anonymous pipes. Network work
    // and its cancellation are driven by this one async runtime, no desktop.
    let (tx, mut commands) = tokio::sync::mpsc::channel(3);
    thread::Builder::new()
        .name("katakage-lab-control".into())
        .spawn(move || {
            while let Ok(Some(data)) = wire::read_frame(&mut input, wire::COMMAND_CAP) {
                let Ok(command) = Job::decode(&data, origin) else {
                    break;
                };
                if tx.blocking_send(command).is_err() {
                    break;
                }
            }
        })?;
    #[cfg(target_os = "linux")]
    let sandbox_abi = if let Some((own, endpoint)) = before {
        use super::lab_linux_sandbox as policy;
        policy::filter_brokered_transport()?;
        policy::require_denied(std::fs::File::open(own))?;
        policy::require_denied(std::net::TcpStream::connect_timeout(
            &endpoint,
            Duration::from_secs(2),
        ))?;
        sandbox_abi | BROKERED_FLAG
    } else {
        sandbox_abi
    };
    let mut output = BufWriter::new(io::stdout().lock());
    wire::write_frame(
        &mut output,
        &wire::ready(std::process::id(), sandbox_abi),
        wire::RECEIPT_CAP,
    )?;
    runtime.block_on(async move {
        let mut queued = None;
        let mut last_id = 0;
        loop {
            let cmd = if let Some(c) = queued.take() {
                c
            } else if let Some(c) = commands.recv().await {
                c
            } else {
                return Ok(());
            };
            let Job::Read(id, partition, target) = cmd else {
                continue;
            };
            if id <= last_id {
                return Err(wire::invalid());
            }
            last_id = id;
            // Request budgets also check this within the transport. A control
            // message immediately drops the active socket future here.
            let flag = AtomicBool::new(false);
            let request = async {
                if lab_dns::allowed_probe(origin, &target) {
                    return Err(Failure {
                        reason: lab_dns::check(origin, &target).await,
                        at: target,
                    });
                }
                let transport = pool.for_read(partition).map_err(|reason| Failure {
                    reason,
                    at: target.clone(),
                })?;
                transport.fetch(target, &flag).await
            };
            tokio::pin!(request);
            'active: loop {
                tokio::select! {
                    biased;
                    command = commands.recv() => match command {
                        None => return Ok(()),
                        Some(Job::Cancel(n)) if n == id => break 'active,
                        Some(Job::Cancel(n)) if n < id => {},
                        Some(Job::Cancel(_)) => return Err(wire::invalid()),
                        Some(read @ Job::Read(..)) => { queued = Some(read); break 'active; }
                    },
                    result = &mut request => {
                        let packet = wire::reply(id, result)?;
                        wire::write_frame(&mut output, &packet, wire::RECEIPT_CAP)?;
                        break 'active;
                    },
                }
            }
        }
    })
}
