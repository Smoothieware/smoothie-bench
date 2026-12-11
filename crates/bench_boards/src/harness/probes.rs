//! Host-side checks of a running board: HTTP, WebSocket console and port ownership.
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// `GET /` on a board's HTTP port: true when anything answered. Unlike [`FleetRunner::wait_http_all`] it never
/// touches the record channel, so it suits a board whose channel belongs to a simulator process.
#[must_use]
pub fn http_answers(port: u16) -> bool {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else { return false };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    if stream.write_all(b"GET / HTTP/1.0\r\nHost: smoothie\r\n\r\n").is_err() {
        return false;
    }
    let mut buffer = [0u8; 64];
    matches!(stream.read(&mut buffer), Ok(n) if n > 0)
}

/// Sends each line to the WebSocket `/command` console on `port` and returns the text answers. It never touches
/// the record channel (the simulator grants time meanwhile); each line waits up to `per_line` for its answer and
/// stops early after 300 ms of quiet once something arrived.
#[must_use]
pub fn ws_console(port: u16, lines: &[&str], per_line: Duration) -> String {
    let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else { return String::new() };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
    let _ = stream.write_all(b"GET /command HTTP/1.1\r\nHost: smoothie\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n");
    let mut buffer = [0u8; 4096];
    let handshake_end = Instant::now() + per_line;
    let mut head = Vec::new();
    while Instant::now() < handshake_end && !head.windows(4).any(|w| w == b"\r\n\r\n") {
        if let Ok(n) = stream.read(&mut buffer) {
            head.extend_from_slice(&buffer[..n]);
            if n == 0 {
                break;
            }
        }
    }
    let mut text = String::new();
    for line in lines {
        let payload = format!("{line}\n");
        let mut frame = vec![0x81, 0x80 | payload.len() as u8, 1, 2, 3, 4];
        frame.extend(payload.bytes().enumerate().map(|(i, b)| b ^ [1u8, 2, 3, 4][i % 4]));
        let _ = stream.write_all(&frame);
        let end = Instant::now() + per_line;
        let mut raw = Vec::new();
        let mut last_data: Option<Instant> = None;
        while Instant::now() < end {
            match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    raw.extend_from_slice(&buffer[..n]);
                    last_data = Some(Instant::now());
                }
                Err(_) => {
                    if last_data.is_some_and(|t| t.elapsed() > Duration::from_millis(300)) {
                        break;
                    }
                }
            }
        }
        text.push_str(&unframe(&raw));
    }
    text
}

/// Pid of the process listening on 127.0.0.1 TCP `port`, found through `/proc/net/tcp` and `/proc/<pid>/fd`.
#[must_use]
pub fn port_owner(port: u16) -> Option<u32> {
    let table = std::fs::read_to_string("/proc/net/tcp").ok()?;
    let inode = table.lines().skip(1).find_map(|line| {
        let cols: Vec<&str> = line.split_whitespace().collect();
        let local = cols.get(1)?;
        let (_, hex) = local.split_once(':')?;
        (u16::from_str_radix(hex, 16).ok()? == port && *cols.get(3)? == "0A")
            .then(|| cols.get(9).map(|i| (*i).to_owned()))?
    })?;
    let needle = format!("socket:[{inode}]");
    for entry in std::fs::read_dir("/proc").ok()?.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        let Ok(fds) = std::fs::read_dir(entry.path().join("fd")) else { continue };
        for fd in fds.flatten() {
            if std::fs::read_link(fd.path()).is_ok_and(|t| t.to_string_lossy() == needle) {
                return Some(pid);
            }
        }
    }
    Some(0)
}

/// Text payloads of the unmasked server frames in `raw`; a truncated last frame contributes what arrived.
pub(super) fn unframe(raw: &[u8]) -> String {
    let mut text = String::new();
    let mut at = 0;
    while at + 2 <= raw.len() {
        let mut length = usize::from(raw[at + 1] & 0x7f);
        let mut start = at + 2;
        if length == 126 && start + 2 <= raw.len() {
            length = usize::from(u16::from_be_bytes([raw[start], raw[start + 1]]));
            start += 2;
        }
        let end = (start + length).min(raw.len());
        if raw[at] & 0x0f == 1 || raw[at] & 0x0f == 0 {
            text.push_str(&String::from_utf8_lossy(&raw[start.min(end)..end]));
        }
        at = end;
    }
    text
}
