//! One-board smoke run: start one firmware process on a user-mode network and fetch `GET /` through
//! the redirected HTTP port (plan 13 M1 smoke; not the fleet gate).
use crate::fleet::{prepare_stored_fleet, FleetProcesses, NetworkInput};
use crate::record_channel::{open_pair, Observed, RecordChannel};
use crate::user_network::{UserNetworkBoard, UserNetworkHub};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::fd::RawFd;
use std::time::{Duration, Instant};

/// Result of a smoke run.
#[derive(Debug)]
pub struct SmokeReport {
    /// First line of the HTTP answer, when one arrived.
    pub status_line: Option<String>,
    /// Child start errors reported by the fleet.
    pub errors: Vec<String>,
    /// Records seen on the record channel (HELLO, PACE, per-kind counts).
    pub records: Observed,
    /// Child state seen just before shutdown.
    pub child: String,
    /// What the board's console answered to `ls /demo/gcode` (the read-only demo G-code volume).
    pub demo: String,
}

/// Boots board 0 from `firmware` with SD folder `<root>/board0/sd` and probes `http_port`.
///
/// # Errors
/// Returns a message when the fleet or the network cannot be prepared.
pub fn smoke_one_board(
    firmware: &str,
    root: &str,
    http_port: u16,
    ws_port: u16,
    wait: Duration,
) -> Result<SmokeReport, String> {
    let mut fds = [0 as RawFd; 2];
    // SAFETY: valid array; datagram pair, both ends nonblocking.
    if unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_DGRAM, 0, fds.as_mut_ptr()) } != 0 {
        return Err(format!("socketpair: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: fds[0] is a valid descriptor we own.
    unsafe {
        for fd in fds {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
    }
    // Landlock read/execute grants for the firmware binary's directory and the dynamic loader's libraries.
    let mut runtime = Vec::new();
    let firmware_dir = std::path::Path::new(firmware).parent().map(|p| p.to_path_buf()).unwrap_or_default();
    for dir in [
        firmware_dir.as_path(),
        std::path::Path::new("/usr"),
        std::path::Path::new("/lib"),
        std::path::Path::new("/lib64"),
        std::path::Path::new("/etc"),
    ] {
        if let Ok(handle) = std::fs::File::open(dir) {
            runtime.push(std::os::fd::IntoRawFd::into_raw_fd(handle));
        }
    }
    // The `/demo` volume, as for every board the bench starts: a shared cache folder and one request socket.
    let demo_dir = std::path::Path::new(root).join("demo");
    let cache = bench_demo::cache::Cache::open(&demo_dir).map_err(|e| format!("demo cache: {e}"))?;
    let mut demo = bench_demo::service::DemoService::new(cache);
    let demo_root_fd =
        std::os::fd::IntoRawFd::into_raw_fd(std::fs::File::open(&demo_dir).map_err(|e| format!("demo cache: {e}"))?);
    runtime.push(demo_root_fd);
    let demo_socket = demo.add_board().map_err(|e| format!("demo socket: {e}"))?;
    let demo_fd = std::os::fd::AsRawFd::as_raw_fd(&demo_socket);
    let (bench_end, firmware_end) = open_pair()?;
    let mut channel = RecordChannel::new(bench_end);
    let mut stored = prepare_stored_fleet(
        root,
        &[NetworkInput {
            index: 0,
            tap_name: "user0".into(),
            descriptor: fds[1],
            link_up: true,
            user_link: true,
        }],
        firmware,
        &runtime,
    )
    .map_err(|e| e.join("; "))?;
    for launch in &mut stored.launches {
        launch.arguments.extend([
            format!("--bench-fd={firmware_end}"),
            "--bench-format=steps".into(),
            "--bench-pace".into(),
            "--bench-generation=7".into(),
        ]);
        launch.allowed_descriptors.extend([firmware_end, demo_fd, demo_root_fd]);
        launch.arguments.extend([format!("--bench-demo-fd={demo_fd}"), format!("--bench-demo-root={demo_root_fd}")]);
    }
    let _hub = UserNetworkHub::start(&[UserNetworkBoard {
        frame_descriptor: fds[0],
        bind: std::net::Ipv4Addr::LOCALHOST,
        forwards: vec![(http_port, 80), (ws_port, 80)],
    }])?;
    let mut processes = FleetProcesses::default();
    let (errors, failed) = processes.start(&stored.launches);
    let mut report =
        SmokeReport { status_line: None, errors, records: Observed::default(), child: String::new(), demo: String::new() };
    if failed == 0 {
        let deadline = Instant::now() + wait;
        while Instant::now() < deadline && report.status_line.is_none() {
            channel.request_hello();
            channel.grant(2_000_000_000);
            channel.poll(500);
            if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", http_port)) {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let _ = stream.write_all(b"GET / HTTP/1.0\r\nHost: smoothie\r\n\r\n");
                let mut text = String::new();
                let mut buf = [0u8; 256];
                if let Ok(n) = stream.read(&mut buf) {
                    text.push_str(&String::from_utf8_lossy(&buf[..n]));
                }
                report.status_line = text.lines().next().map(str::to_owned).filter(|l| l.starts_with("HTTP"));
            }
        }
    }
    if report.status_line.is_some() {
        // Provoke PWM duty changes: send G-code lines over the board's WebSocket console.
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", ws_port)) {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let _ = stream.write_all(b"GET /command HTTP/1.1\r\nHost: smoothie\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n");
            let mut hs = [0u8; 512];
            let _ = stream.read(&mut hs);
            for line in ["M280 S5\n", "M280 S8\n", "M3 S0.5\n"] {
                let mut frame = vec![0x81, 0x80 | line.len() as u8, 1, 2, 3, 4];
                frame.extend(line.bytes().enumerate().map(|(i, b)| b ^ [1u8, 2, 3, 4][i % 4]));
                let _ = stream.write_all(&frame);
            }
            let mut back = [0u8; 256];
            let _ = stream.read(&mut back);
        }
        channel.grant(4_000_000_000);
        for _ in 0..6 {
            channel.poll(500);
        }
        report.demo = crate::harness::ws_console(ws_port, &["ls /demo/gcode"], Duration::from_secs(5));
    }
    report.records = channel.seen.clone();
    report.child = format!("{:?}", processes.poll(0));
    let _ = processes.stop_all(1000, 2000);
    drop((demo, demo_socket));
    Ok(report)
}
