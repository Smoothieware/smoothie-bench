//! Network shell commands of `Network.cpp` as the bench's exact board answers them: `net`, `ntp` and `wget`.
//!
//! The exact board sits behind a user-space network (libslirp) with the firmware's static address 10.0.2.15,
//! gateway and DNS 192.168.1.1. That DNS server does not exist there, so name lookups fail (`ntp` always prints
//! `NTP failed`, `wget` of a host name fails); a dotted address is reached through the NAT, 10.0.2.2 being the
//! bench host. The fast board does the same with ordinary sockets.
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::config_set::shift_parameter;
use super::{Ctx, Reply};

/// `net -k` was run (`Network::set_abort`).
static ABORTED: AtomicBool = AtomicBool::new(false);
/// Socket timeouts of a `wget` (FreeRTOS+TCP's default connect and receive timeouts are 20 s and 5 s).
const CONNECT: Duration = Duration::from_secs(20);
const RECEIVE: Duration = Duration::from_secs(5);

/// `net [-n] [-k]`.
pub fn net(ctx: &Ctx, args: &str, reply: &mut Reply) {
    reply.no_response = true;
    if ABORTED.load(Ordering::Relaxed) {
        reply.print("Network has been shutdown\n");
        reply.no_response = false;
        return;
    }
    reply.print("IP Address: 10.0.2.15\n");
    reply.print("Subnet Mask: 255.255.255.0\n");
    reply.print("Gateway Address: 192.168.1.1\n");
    reply.print("DNS Server Address: 192.168.1.1\n");
    let mut params = args.to_owned();
    let (mut netstat, mut kill) = (false, false);
    while !params.is_empty() {
        match shift_parameter(&mut params).as_str() {
            "-n" => netstat = true,
            "-k" => kill = true,
            _ => {}
        }
    }
    if netstat {
        reply.print("\nNetstat...\n");
        reply.print(ctx.with(|b| socket_table(b.consoles.len(), b.io.now_us)));
    }
    if kill {
        ABORTED.store(true, Ordering::Relaxed);
        ctx.with(|b| b.unsupported("net -k (the fast board keeps its HTTP and WebSocket ports open)"));
    }
}

/// `netstat` (`Hal/network/src/netstat.cpp`) as the exact board shows it: the HTTP listener on port 80 (its
/// keep-alive age is the time since boot, in ms ticks) and one established connection per open WebSocket
/// console (the consoles share port 80 through the HTTP upgrade). The bench's NAT picks the remote ports,
/// which the fast board does not see: they print as 0.
fn socket_table(consoles: usize, now_us: u64) -> String {
    use std::fmt::Write as _;
    let age = (now_us / 1000).min(999_999);
    let mut text = String::from("Prot Port IP-Remote         : Port R/T Status        Alive   tmout Child\n");
    let _ = writeln!(
        text,
        "TCP {:5} {:<16}ip:{:5} {}/{} {:<13.13} {:6} {:6} {}/12",
        80, "0.0.0.0", 0, 0, 0, "eTCP_LISTEN", age, 0, consoles
    );
    for _ in 0..consoles {
        let _ = writeln!(
            text,
            "TCP {:5} {:<16}ip:{:5} {}/{} {:<13.13} {:6} {:6}",
            80, "10.0.2.2", 0, 1, 1, "eESTABLISHED", 0, 100
        );
    }
    let _ = writeln!(text, "Total: {} sockets", consoles + 1);
    text
}

/// `ntp`: the lookup of `pool.ntp.org` fails behind the bench's network.
pub fn ntp(reply: &mut Reply) {
    reply.print("NTP failed\n");
}

/// `wget url [outfn]`: an HTTP/1.0 GET on port 80, the body printed or written to `outfn`.
pub fn wget(args: &str, reply: &mut Reply) {
    let mut params = args.to_owned();
    let url = shift_parameter(&mut params);
    if url.is_empty() {
        reply.print("url required: eg http://smoothieware.org/firmware.bin\n");
        return;
    }
    let file = if params.is_empty() { None } else { Some(shift_parameter(&mut params)) };
    if !fetch(&url, file.as_deref(), reply) {
        reply.print("\nfailed to get url");
    }
    reply.print("\n");
}

/// `splitURL`: `http://host/path` (the path keeps its leading slash).
fn split_url(url: &str) -> Option<(&str, &str)> {
    let at = url.find("http://")? + 7;
    let slash = url[at..].find('/')? + at;
    Some((&url[at..slash], &url[slash..]))
}

/// The address `connectsocket` reaches: a dotted IPv4 only (`FreeRTOS_inet_addr`), the NAT host mapped to loopback.
fn address(host: &str) -> Option<SocketAddrV4> {
    let ip: Ipv4Addr = host.parse().ok()?;
    if ip.is_unspecified() {
        return None;
    }
    let ip = if ip == Ipv4Addr::new(10, 0, 2, 2) { Ipv4Addr::LOCALHOST } else { ip };
    Some(SocketAddrV4::new(ip, 80))
}

/// `wget()`: false on any failure (its diagnostics go to the firmware's log, not the console).
fn fetch(url: &str, file: Option<&str>, reply: &mut Reply) -> bool {
    let Some((host, path)) = split_url(url) else { return false };
    let Some(addr) = address(host) else { return false };
    let Ok(mut conn) = TcpStream::connect_timeout(&addr.into(), CONNECT) else { return false };
    let _ = conn.set_read_timeout(Some(RECEIVE));
    let request = format!("GET {path} HTTP/1.0\r\nHost: {host}\r\n\r\n\r\n");
    if conn.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut data = Vec::new();
    if conn.read_to_end(&mut data).is_err() && data.is_empty() {
        return false;
    }
    let Some(split) = data.windows(4).position(|w| w == b"\r\n\r\n") else { return false };
    let head = String::from_utf8_lossy(&data[..split]);
    let code =
        head.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse::<u16>().ok());
    if code != Some(200) {
        return false;
    }
    let body = &data[split + 4..];
    match file {
        None => {
            reply.print(String::from_utf8_lossy(body));
            true
        }
        Some(name) => std::fs::write(name.trim_start_matches("/sd/"), body).is_ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::{address, split_url};

    #[test]
    fn url_and_address() {
        assert_eq!(split_url("http://10.0.2.2/a/b.bin"), Some(("10.0.2.2", "/a/b.bin")));
        assert_eq!(split_url("http://host"), None);
        assert_eq!(split_url("ftp://host/x"), None);
        assert_eq!(address("10.0.2.2").map(|a| a.ip().octets()), Some([127, 0, 0, 1]));
        assert!(address("smoothieware.org").is_none());
        assert!(address("10.0.2.2:8080").is_none());
    }
}
