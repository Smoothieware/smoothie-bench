//! Multi-board fleet runner: N real firmware processes on user-mode networks, one record channel per board,
//! a crash policy (three restarts per window, then `board.crash_loop`) and HTTP/WebSocket helpers (plan 13 AB-16).
//! Used by the fleet scenario tests and `bench-cli`; the main-process supervisor of M2 reuses this module.
use crate::child::ChildState;
use crate::fleet::{prepare_stored_fleet, FleetProcesses, InstanceLaunch, NetworkInput, StoredFleet};
use crate::ports::default_port_map;
use crate::record_channel::{open_pair, RecordChannel};
use crate::user_network::{UserNetworkBoard, UserNetworkHub};
use bench_config::PortMap;
use bench_types::warning::BOARD_CRASH_LOOP;
use bench_types::BoardId;
mod probes;
use probes::unframe;
pub use probes::{http_answers, port_owner, ws_console};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::time::{Duration, Instant};

/// Health of one board after [`FleetRunner::watch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BoardHealth {
    /// Process alive.
    Running,
    /// Restarted after a crash during this watch.
    Restarted,
    /// Crash loop: not restarted, carries the warning code.
    Failed(&'static str),
}

/// Per-board bookkeeping.
#[derive(Clone, Debug, Default)]
pub struct BoardLog {
    /// Restarts performed by the crash policy or by `restart`.
    pub restarts: u32,
    /// Description of the last exit, such as `signal 9` or `exit 1`.
    pub last_exit: String,
    /// Generation passed to the firmware at its last start.
    pub generation: u32,
    /// Set after a crash loop.
    pub failed: bool,
    crashes: Vec<Instant>,
}

/// One board a fleet starts.
#[derive(Clone, Debug)]
pub struct BoardSlot {
    /// Board number: folder `board<index>` under the root.
    pub index: u16,
    /// Host address and port redirects.
    pub ports: PortMap,
    /// Generation passed to the firmware at its first start.
    pub generation: u32,
    /// Real firmware (`exact`) or the fast board (`fast`, plan 31); the fleet's executable must match.
    pub emulation: bench_types::firmware::BoardEmulation,
    /// Makera model number when the fleet's executable is the Makera firmware.
    pub makera_model: Option<u8>,
}

impl BoardSlot {
    /// Board `index` with the default map for `base` (HTTP `base + 2k`, WebSocket the next port), generation 1.
    #[must_use]
    pub fn numbered(index: u16, base: u16) -> Self {
        let id = BoardId::from_index(u8::try_from(index).unwrap_or(u8::MAX));
        Self { index, ports: default_port_map(&id, base), generation: 1, emulation: bench_types::firmware::BoardEmulation::Exact, makera_model: None }
    }

    fn port(&self, name: &str) -> u16 {
        self.ports.redirects.iter().find(|r| r.name == name).map_or(0, |r| r.host_port)
    }
}

/// A running fleet.
pub struct FleetRunner {
    pub http: Vec<u16>,
    pub ws: Vec<u16>,
    pub channels: Vec<RecordChannel>,
    /// Firmware console capture per board (200-line ring and mapped warnings).
    pub outputs: Vec<crate::output::Output>,
    pub logs: Vec<BoardLog>,
    pub processes: FleetProcesses,
    launches: Vec<InstanceLaunch>,
    root: String,
    sim_us: u64,
    max_restarts: usize,
    window: Duration,
    _stored: StoredFleet,
    _hub: Option<UserNetworkHub>,
    _demo: bench_demo::service::DemoService,
    ids: Vec<u16>,
    record_senders: Vec<RawFd>,
    // Declared last: closed after the processes and the network that use them are gone.
    _fds: Vec<OwnedFd>,
}

/// Takes ownership of a descriptor this module created or opened.
fn owned(fd: RawFd) -> OwnedFd {
    // SAFETY: each descriptor is passed here exactly once, and closed only by the returned value.
    unsafe { OwnedFd::from_raw_fd(fd) }
}

fn nonblocking(fd: RawFd) {
    // SAFETY: fd is a valid descriptor owned by the caller.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
    }
}

impl FleetRunner {
    /// Starts `count` boards from `firmware` with data under `root`; ports are `base + 2k` (HTTP) and `base + 2k + 1` (WebSocket).
    ///
    /// # Errors
    /// Returns a message when the storage, network or a child cannot be prepared.
    pub fn start(
        firmware: &str,
        root: &str,
        count: usize,
        base_port: u16,
        max_restarts: usize,
        window: Duration,
    ) -> Result<Self, String> {
        let slots: Vec<BoardSlot> = (0..count)
            .map(|k| BoardSlot::numbered(u16::try_from(k).unwrap_or(u16::MAX), base_port))
            .collect();
        Self::start_boards(firmware, root, &slots, max_restarts, window)
    }

    /// Starts the boards of `slots`; the runner's per-board vectors are in slot order.
    ///
    /// # Errors
    /// Returns a message when the storage, network or a child cannot be prepared.
    pub fn start_boards(
        firmware: &str,
        root: &str,
        slots: &[BoardSlot],
        max_restarts: usize,
        window: Duration,
    ) -> Result<Self, String> {
        let mut binds = Vec::new();
        for slot in slots {
            let k = slot.index;
            let sd = std::path::Path::new(root).join(format!("board{k}")).join("sd").join("config.ini");
            if let Ok(bytes) = std::fs::read(&sd) {
                let config = bench_config::smoothie::ConfigDocument::parse(&bytes);
                if let Some(first) = bench_config::smoothie::check_module_policy(&config).first() {
                    return Err(format!(
                        "{}: board{k}: module {} unsupported at line {}",
                        bench_types::warning::BOARD_UNSUPPORTED_MODULE,
                        first.module,
                        first.line
                    ));
                }
            }
            let bind: Ipv4Addr = slot
                .ports
                .bind
                .parse()
                .map_err(|_| format!("board{k}: {:?} is not an IPv4 address", slot.ports.bind))?;
            binds.push(bind);
            for redirect in &slot.ports.redirects {
                let port = redirect.host_port;
                if let Some(pid) = port_owner(port) {
                    return Err(format!(
                        "{}: board{k}: port {port} is held by pid {pid}",
                        bench_types::warning::BOARD_PORT_IN_USE
                    ));
                }
            }
        }
        let count = slots.len();
        let mut fds_keep = Vec::new();
        let mut inputs = Vec::new();
        let mut hub_boards = Vec::new();
        let (mut http, mut ws) = (Vec::new(), Vec::new());
        let mut fast_listeners = Vec::new();
        for (slot, bind) in slots.iter().zip(binds) {
            let mut pair = [0 as RawFd; 2];
            // SAFETY: valid array for the socketpair.
            if unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_DGRAM, 0, pair.as_mut_ptr()) } != 0 {
                return Err(format!("socketpair: {}", std::io::Error::last_os_error()));
            }
            pair.iter().copied().for_each(nonblocking);
            fds_keep.extend(pair.map(owned));
            http.push(slot.port("http"));
            ws.push(slot.port("ws"));
            inputs.push(NetworkInput {
                index: slot.index,
                tap_name: format!("user{}", slot.index),
                descriptor: pair[1],
                link_up: true,
                user_link: true,
            });
            if slot.emulation == bench_types::firmware::BoardEmulation::Fast || slot.makera_model.is_some() {
                fast_listeners.push(Some(crate::fast_launch::bind_listeners(slot.index, bind, &slot.ports)?));
            } else {
                fast_listeners.push(None);
                let forwards = slot.ports.redirects.iter().map(|r| (r.host_port, r.guest_port)).collect();
                hub_boards.push(UserNetworkBoard { frame_descriptor: pair[0], bind, forwards });
            }
        }
        let firmware_dir =
            std::path::Path::new(firmware).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let mut runtime = Vec::new();
        for dir in
            [firmware_dir.as_path(), "/usr".as_ref(), "/lib".as_ref(), "/lib64".as_ref(), "/etc".as_ref()]
        {
            if let Ok(handle) = std::fs::File::open(dir) {
                let fd = std::os::fd::IntoRawFd::into_raw_fd(handle);
                runtime.push(fd);
                fds_keep.push(owned(fd));
            }
        }
        // The `/demo` volume: one cache folder shared by every board (read-only to the firmware through a directory
        // descriptor), and one request socket per board for on-demand generation.
        let demo_dir = std::path::Path::new(root).join("demo");
        let cache = bench_demo::cache::Cache::open(&demo_dir).map_err(|e| format!("demo cache: {e}"))?;
        let mut demo = bench_demo::service::DemoService::new(cache);
        let demo_root = std::fs::File::open(&demo_dir).map_err(|e| format!("demo cache: {e}"))?;
        let demo_root_fd = std::os::fd::IntoRawFd::into_raw_fd(demo_root);
        runtime.push(demo_root_fd);
        fds_keep.push(owned(demo_root_fd));
        let mut stored = prepare_stored_fleet(root, &inputs, firmware, &runtime).map_err(|e| e.join("; "))?;
        let mut channels = Vec::new();
        let mut record_senders = Vec::new();
        let mut outputs = Vec::new();
        for ((slot, launch), listeners) in slots.iter().zip(&mut stored.launches).zip(&mut fast_listeners) {
            if let Some(listeners) = listeners.take() {
                crate::fast_launch::convert_launch(launch, &listeners);
                fds_keep.extend(listeners);
            }
            let output = crate::output::Output::new(&format!("board{}", slot.index))?;
            launch.output_fd = Some(output.write_fd());
            outputs.push(output);
            let (bench_end, firmware_end) = open_pair()?;
            fds_keep.push(owned(firmware_end));
            record_senders.push(firmware_end);
            channels.push(RecordChannel::new(bench_end));
            launch.arguments.extend([
                format!("--bench-fd={firmware_end}"),
                "--bench-pace".into(),
                format!("--bench-generation={}", slot.generation),
            ]);
            launch.allowed_descriptors.push(firmware_end);
            if let Some(model) = slot.makera_model {
                launch.arguments.push(format!("--model={model}"));
                continue;
            }
            launch.arguments.push(if slot.emulation == bench_types::firmware::BoardEmulation::Fast {
                "--bench-format=moves".into()
            } else {
                "--bench-format=steps".into()
            });
            let demo_socket = demo.add_board().map_err(|e| format!("demo socket: {e}"))?;
            let demo_fd = std::os::fd::AsRawFd::as_raw_fd(&demo_socket);
            fds_keep.push(OwnedFd::from(demo_socket));
            launch.arguments.extend([format!("--bench-demo-fd={demo_fd}"), format!("--bench-demo-root={demo_root_fd}")]);
            launch.allowed_descriptors.extend([demo_fd, demo_root_fd]);
        }
        let hub = if hub_boards.is_empty() { None } else { Some(UserNetworkHub::start(&hub_boards)?) };
        let mut processes = FleetProcesses::default();
        let (errors, failed) = processes.start(&stored.launches);
        if failed > 0 {
            let _ = processes.stop_all(500, 1000);
            return Err(errors.join("; "));
        }
        let launches = stored.launches.clone();
        let logs = slots
            .iter()
            .map(|slot| BoardLog { generation: slot.generation, ..BoardLog::default() })
            .collect();
        Ok(Self {
            http,
            ws,
            channels,
            outputs,
            logs,
            processes,
            launches,
            root: std::fs::canonicalize(root).map_err(|e| e.to_string())?.to_string_lossy().into_owned(),
            sim_us: 0,
            max_restarts,
            window,
            _stored: stored,
            _hub: hub,
            _demo: demo,
            ids: slots.iter().map(|slot| slot.index).collect(),
            record_senders,
            _fds: fds_keep,
        })
    }

    /// Returns the firmware sender's queued bytes and buffer size without draining records.
    ///
    /// # Errors
    /// Returns an error if the board or socket measurement is unavailable.
    pub fn record_send_queue(&self, board: usize) -> std::io::Result<(i32, i32)> {
        let fd = *self
            .record_senders
            .get(board)
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "unknown board"))?;
        let mut queued = 0_i32;
        let mut capacity = 0_i32;
        let mut length = size_of_val(&capacity) as libc::socklen_t;
        // SAFETY: _fds owns fd, and both output buffers have the size of a C int.
        let result = unsafe { libc::ioctl(fd, libc::TIOCOUTQ, &mut queued) };
        if result != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let result = unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_SNDBUF,
                (&mut capacity as *mut i32).cast(),
                &mut length,
            )
        };
        if result != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok((queued, capacity))
    }

    /// SD folder of board `k`.
    #[must_use]
    pub fn sd_dir(&self, k: usize) -> std::path::PathBuf {
        std::path::Path::new(&self.root).join(format!("board{}", self.ids[k])).join("sd")
    }

    /// Simulated time granted to every board so far.
    #[must_use]
    pub fn granted_us(&self) -> u64 {
        self.sim_us
    }

    /// Grants `advance_us` more simulated time to all boards (0 keeps them frozen) and drains their records for `poll_ms`.
    pub fn pump(&mut self, advance_us: u64, poll_ms: i32) {
        self.sim_us += advance_us;
        for output in &mut self.outputs {
            output.drain();
        }
        for channel in &mut self.channels {
            if channel.seen.hello_count == 0 {
                channel.request_hello();
            }
            channel.grant(self.sim_us.max(1));
            channel.poll(poll_ms);
        }
    }

    /// Grants every board `lead_us` beyond the furthest simulated time any of them has reported, then drains records.
    pub fn follow(&mut self, lead_us: u64, poll_ms: i32) {
        let furthest = self.channels.iter().map(|c| c.seen.max_time_us).max().unwrap_or(0);
        let target = (furthest + lead_us).max(self.sim_us);
        self.pump(target - self.sim_us, poll_ms);
    }

    /// Applies the crash policy to every board; returns each board's health.
    pub fn watch(&mut self) -> Vec<BoardHealth> {
        self.watch_before_restart(|_| {})
    }

    /// Applies crash policy, allowing the caller to capture launch data before replacing a process.
    pub fn watch_before_restart(&mut self, mut before_restart: impl FnMut(usize)) -> Vec<BoardHealth> {
        let mut out = Vec::new();
        for k in 0..self.logs.len() {
            if self.logs[k].failed {
                out.push(BoardHealth::Failed(BOARD_CRASH_LOOP));
                continue;
            }
            let status = self.processes.poll(k).process;
            if status.state == ChildState::Running {
                out.push(BoardHealth::Running);
                continue;
            }
            self.logs[k].last_exit = match status.state {
                ChildState::Signalled => format!("signal {}", status.signal),
                _ => format!("exit {}", status.exit_code),
            };
            let now = Instant::now();
            let window = self.window;
            self.logs[k].crashes.retain(|t| now.duration_since(*t) < window);
            self.logs[k].crashes.push(now);
            if self.logs[k].crashes.len() > self.max_restarts {
                self.logs[k].failed = true;
                out.push(BoardHealth::Failed(BOARD_CRASH_LOOP));
                continue;
            }
            before_restart(k);
            out.push(if self.restart(k).is_ok() {
                BoardHealth::Restarted
            } else {
                BoardHealth::Failed(BOARD_CRASH_LOOP)
            });
        }
        out
    }

    /// Restarts board `k` (same ports and SD) with the generation increased by one and a new record channel, so
    /// commands still queued for the previous process die with it.
    ///
    /// # Errors
    /// Returns the error number text from the process set.
    pub fn restart(&mut self, k: usize) -> Result<(), String> {
        let generation = self.logs[k].generation + 1;
        let (bench_end, firmware_end) = open_pair()?;
        let (channel, firmware_end_owner) = (RecordChannel::new(bench_end), owned(firmware_end));
        let previous = self.record_senders[k];
        let launch = &mut self.launches[k];
        for argument in &mut launch.arguments {
            if argument.starts_with("--bench-generation=") {
                *argument = format!("--bench-generation={generation}");
            } else if argument.starts_with("--bench-fd=") {
                *argument = format!("--bench-fd={firmware_end}");
            }
        }
        for descriptor in &mut launch.allowed_descriptors {
            if *descriptor == previous {
                *descriptor = firmware_end;
            }
        }
        let result = self.processes.restart(k, &self.launches[k], 1000, 2000);
        // The launch now names the new pair, so keep it whether or not this start succeeded.
        if let Some(slot) = self._fds.iter_mut().find(|fd| fd.as_raw_fd() == previous) {
            *slot = firmware_end_owner;
        }
        self.record_senders[k] = firmware_end;
        self.channels[k].reconnect(channel);
        if result.error != 0 {
            return Err(format!("restart board{k}: error {}", result.error));
        }
        self.logs[k].generation = generation;
        self.logs[k].restarts += 1;
        Ok(())
    }

    /// Process id of board `k`'s firmware.
    #[must_use]
    pub fn pid(&self, k: usize) -> i32 {
        self.processes.pid(k)
    }

    /// Sends `signal` to board `k`'s firmware process.
    pub fn signal(&self, k: usize, signal: i32) {
        // SAFETY: plain kill(2) on a pid this runner started.
        unsafe { libc::kill(self.pid(k), signal) };
    }

    /// `GET path` on board `k`'s HTTP port: `(status, body)`.
    #[must_use]
    pub fn http_get(&self, k: usize, path: &str) -> Option<(u16, Vec<u8>)> {
        let mut stream = TcpStream::connect(("127.0.0.1", self.http[k])).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        stream.write_all(format!("GET {path} HTTP/1.0\r\nHost: smoothie\r\n\r\n").as_bytes()).ok()?;
        let mut data = Vec::new();
        let _ = stream.read_to_end(&mut data);
        let split = data.windows(4).position(|w| w == b"\r\n\r\n").map_or(data.len(), |p| p + 4);
        let head = String::from_utf8_lossy(&data[..split.min(data.len())]).into_owned();
        let status = head.split(' ').nth(1)?.parse().ok()?;
        Some((status, data[split..].to_vec()))
    }

    /// Waits until every board answers `GET /index.html` with any HTTP status, pumping grants meanwhile.
    pub fn wait_http_all(&mut self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            self.follow(3_000_000, 20);
            if (0..self.http.len()).all(|k| self.http_get(k, "/").is_some()) {
                return true;
            }
        }
        false
    }

    /// Opens `/command` on board `k`'s WebSocket port, sends each line and returns the concatenated text answers.
    #[must_use]
    pub fn ws_commands(&mut self, k: usize, lines: &[&str]) -> String {
        let Ok(mut stream) = TcpStream::connect(("127.0.0.1", self.ws[k])) else { return String::new() };
        let _ = stream.set_read_timeout(Some(Duration::from_millis(800)));
        let _ = stream.write_all(b"GET /command HTTP/1.1\r\nHost: smoothie\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n");
        let mut buffer = [0u8; 2048];
        let _ = stream.read(&mut buffer);
        let mut text = String::new();
        for line in lines {
            let payload = format!("{line}\n");
            let mut frame = vec![0x81, 0x80 | payload.len() as u8, 1, 2, 3, 4];
            frame.extend(payload.bytes().enumerate().map(|(i, b)| b ^ [1u8, 2, 3, 4][i % 4]));
            let _ = stream.write_all(&frame);
            self.pump(100_000, 5);
            let mut raw = Vec::new();
            for _ in 0..4 {
                match stream.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => raw.extend_from_slice(&buffer[..n]),
                }
            }
            text.push_str(&unframe(&raw));
        }
        text
    }

    /// Raw HTTP probe text of board `k`: the connect or read error, or the first line of the answer.
    #[must_use]
    pub fn http_probe(&self, k: usize) -> String {
        let mut stream = match TcpStream::connect(("127.0.0.1", self.http[k])) {
            Ok(stream) => stream,
            Err(error) => return format!("connect: {error}"),
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let _ = stream.write_all(b"GET / HTTP/1.0\r\nHost: smoothie\r\n\r\n");
        let mut buffer = [0u8; 200];
        match stream.read(&mut buffer) {
            Ok(n) => format!("read {n} bytes: {:?}", String::from_utf8_lossy(&buffer[..n])),
            Err(error) => format!("read: {error}"),
        }
    }

    /// One line per board: process status, HELLO count, record counts and the last PACE report.
    #[must_use]
    pub fn describe(&mut self) -> String {
        let mut out = String::new();
        for k in 0..self.logs.len() {
            let status = self.processes.poll(k).process;
            let probe = self.http_probe(k);
            let seen = &self.channels[k].seen;
            out.push_str(&format!(
                "board{k}: {:?} exit={} sig={} hello={} kinds={:?} max_time_us={} pace={:?} http={}\n",
                status.state,
                status.exit_code,
                status.signal,
                seen.hello_count,
                seen.kinds,
                seen.max_time_us,
                seen.pace,
                probe
            ));
        }
        out
    }

    /// Stops every board (TERM, then KILL) and returns whether none had to be forced.
    pub fn stop(&mut self) -> bool {
        let result = self.processes.stop_all(1000, 2000);
        result.error == 0 && result.forced.iter().all(|f| !f)
    }

    /// Bounds the requested stop and returns the observed exit statuses.
    pub fn stop_with_deadline(&mut self, grace_ms: u32) -> crate::fleet::StopResult {
        self.processes.stop_all(i32::try_from(grace_ms).unwrap_or(i32::MAX), 2000)
    }
}
