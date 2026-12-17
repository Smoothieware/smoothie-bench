//! Integration tests: a real listener on loopback, a temporary SD folder, a raw TCP client.

use super::websocket::{accept_key, CLOSE_FRAME};
use super::{spawn_servers, NetEvent};
use std::net::SocketAddr;
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

fn start(sd: &Path) -> (SocketAddr, mpsc::UnboundedReceiver<NetEvent>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    let (tx, rx) = mpsc::unbounded_channel();
    spawn_servers(vec![l], sd.to_path_buf(), tx);
    (addr, rx)
}

async fn read_exact_n(s: &mut TcpStream, n: usize) -> Vec<u8> {
    let mut v = vec![0; n];
    tokio::time::timeout(std::time::Duration::from_secs(5), s.read_exact(&mut v)).await.unwrap().unwrap();
    v
}

async fn read_until_closed(s: &mut TcpStream) -> Vec<u8> {
    let mut v = Vec::new();
    // A reset (the server closed while we still sent) ends the read; bytes received so far are kept.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), s.read_to_end(&mut v)).await.unwrap();
    v
}

fn masked(opcode: u8, fin: bool, payload: &[u8]) -> Vec<u8> {
    let key = [0x12, 0x34, 0x56, 0x78];
    let mut f = vec![if fin { 0x80 } else { 0 } | opcode, 0x80 | payload.len() as u8];
    f.extend_from_slice(&key);
    f.extend(payload.iter().enumerate().map(|(i, b)| b ^ key[i % 4]));
    f
}

fn sd_with_www() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("www")).unwrap();
    std::fs::write(d.path().join("www/index.html"), "<h1>hi</h1>").unwrap();
    std::fs::write(d.path().join("www/a.CSS"), "x{}").unwrap();
    std::fs::write(d.path().join("www/b.json"), "{}").unwrap();
    std::fs::write(d.path().join("secret.txt"), "no").unwrap();
    d
}

async fn handshake(addr: SocketAddr, url: &str, key_header: &str) -> TcpStream {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let req = format!("GET {url} HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n{key_header}: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let expect = "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n";
    assert_eq!(read_exact_n(&mut s, expect.len()).await, expect.as_bytes());
    s
}

#[test]
fn accept_value_rfc_example() {
    assert_eq!(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
}

#[test]
fn get_file_and_keep_alive_and_404_and_post() {
    rt().block_on(async {
        let sd = sd_with_www();
        let (addr, _rx) = start(sd.path());
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n").await.unwrap();
        let exp = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nConnection: keep-alive\r\nContent-Length: 11\r\n\r\n<h1>hi</h1>";
        assert_eq!(read_exact_n(&mut s, exp.len()).await, exp.as_bytes());
        s.write_all(b"GET /nope HTTP/1.1\r\n\r\n").await.unwrap();
        let exp = "HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\nConnection: keep-alive\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(read_exact_n(&mut s, exp.len()).await, exp.as_bytes());
        s.write_all(b"POST /index.html HTTP/1.1\r\nContent-Length: 3\r\n\r\nabc").await.unwrap();
        let exp = "HTTP/1.1 400 Bad request\r\nContent-Type: text/html\r\nConnection: keep-alive\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(read_exact_n(&mut s, exp.len()).await, exp.as_bytes());
        // The body was skipped: the connection still serves requests.
        s.write_all(b"GET /index.html HTTP/1.1\r\n\r\n").await.unwrap();
        assert_eq!(read_exact_n(&mut s, 17).await, b"HTTP/1.1 200 OK\r\n");
    });
}

#[test]
fn content_types() {
    rt().block_on(async {
        let sd = sd_with_www();
        let (addr, _rx) = start(sd.path());
        for (url, ct) in [("/a.CSS", "text/css"), ("/b.json", "text/html")] {
            let mut s = TcpStream::connect(addr).await.unwrap();
            s.write_all(format!("GET {url} HTTP/1.1\r\n\r\n").as_bytes()).await.unwrap();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\n");
            assert_eq!(read_exact_n(&mut s, head.len()).await, head.as_bytes());
        }
    });
}

#[test]
fn traversal_and_parse_error() {
    rt().block_on(async {
        let sd = sd_with_www();
        let (addr, _rx) = start(sd.path());
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"GET /../secret.txt HTTP/1.1\r\n\r\n").await.unwrap();
        assert_eq!(read_exact_n(&mut s, 12).await, b"HTTP/1.1 404");
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"garbage\r\n\r\n").await.unwrap();
        assert!(read_until_closed(&mut s).await.is_empty());
    });
}

#[test]
fn upgrade_errors() {
    rt().block_on(async {
        let sd = sd_with_www();
        let (addr, _rx) = start(sd.path());
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"GET /other HTTP/1.1\r\nUpgrade: websocket\r\nSec-WebSocket-Key: k\r\n\r\n")
            .await
            .unwrap();
        assert!(read_until_closed(&mut s).await.starts_with(b"HTTP/1.1 404 Not Found"));
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(b"GET /command HTTP/1.1\r\nUpgrade: websocket\r\n\r\n").await.unwrap();
        assert!(read_until_closed(&mut s).await.starts_with(b"HTTP/1.1 400 Bad request"));
    });
}

#[test]
fn command_round_trip_lowercase_headers_and_fragments() {
    rt().block_on(async {
        let sd = sd_with_www();
        let (addr, mut rx) = start(sd.path());
        let mut s = handshake(addr, "/command", "sec-websocket-key").await;
        let Some(NetEvent::Opened { console, output }) = rx.recv().await else { panic!("no open") };
        s.write_all(&masked(1, true, b"G1 X1\n")).await.unwrap();
        let Some(NetEvent::Input { console: c, bytes }) = rx.recv().await else { panic!("no input") };
        assert_eq!((c, bytes.as_slice()), (console, &b"G1 X1\n"[..]));
        // Fragmented message: text(fin=0) + continuation + ping in between.
        s.write_all(&masked(1, false, b"M1")).await.unwrap();
        s.write_all(&masked(9, true, b"p")).await.unwrap();
        s.write_all(&masked(0, true, b"05\n")).await.unwrap();
        assert_eq!(read_exact_n(&mut s, 3).await, [0x8a, 1, b'p']);
        let Some(NetEvent::Input { bytes, .. }) = rx.recv().await else { panic!("no input") };
        assert_eq!(bytes, b"M105\n");
        output.send("ok\n");
        assert_eq!(read_exact_n(&mut s, 5).await, [0x81, 3, b'o', b'k', b'\n']);
        output.send(vec![b'a'; 300]);
        let h = read_exact_n(&mut s, 4).await;
        assert_eq!(h, [0x81, 126, 1, 44]);
        read_exact_n(&mut s, 300).await;
        output.close();
        assert_eq!(read_until_closed(&mut s).await, CLOSE_FRAME);
        let Some(NetEvent::Closed { console: c }) = rx.recv().await else { panic!("no close") };
        assert_eq!(c, console);
        // A second console gets a new id.
        let _s2 = handshake(addr, "/command", "Sec-WebSocket-Key").await;
        let Some(NetEvent::Opened { console: c2, .. }) = rx.recv().await else { panic!("no open") };
        assert_ne!(c2, console);
    });
}

#[test]
fn client_close_gets_close_frame() {
    rt().block_on(async {
        let sd = sd_with_www();
        let (addr, mut rx) = start(sd.path());
        let mut s = handshake(addr, "/command", "Sec-WebSocket-Key").await;
        let Some(NetEvent::Opened { .. }) = rx.recv().await else { panic!() };
        s.write_all(&masked(8, true, &[3, 232])).await.unwrap();
        assert_eq!(read_until_closed(&mut s).await, CLOSE_FRAME);
        let Some(NetEvent::Closed { .. }) = rx.recv().await else { panic!() };
    });
}

async fn upload(addr: SocketAddr, name: &str, size: &str, data: &[&[u8]]) -> Vec<u8> {
    let mut s = handshake(addr, "/upload", "Sec-WebSocket-Key").await;
    s.write_all(&masked(1, true, name.as_bytes())).await.unwrap();
    s.write_all(&masked(1, true, size.as_bytes())).await.unwrap();
    for d in data {
        s.write_all(&masked(2, true, d)).await.unwrap();
    }
    read_until_closed(&mut s).await
}

#[test]
fn upload_flow() {
    rt().block_on(async {
        let sd = sd_with_www();
        let (addr, _rx) = start(sd.path());
        let mut expect = vec![0x81, 17];
        expect.extend_from_slice(b"ok upload success");
        expect.extend_from_slice(&CLOSE_FRAME);
        let got = upload(addr, "/sd/gcodes/a.gcode", "8", &[b"G1 ", b"X1\nok"]).await;
        // gcodes/ does not exist: the firmware's fopen fails the same way.
        assert_eq!(&got[..2], &[0x81, 22]);
        std::fs::create_dir(sd.path().join("gcodes")).unwrap();
        let got = upload(addr, "/sd/gcodes/a.gcode", "8", &[b"G1 ", b"X1\nok"]).await;
        assert_eq!(got, expect);
        assert_eq!(std::fs::read(sd.path().join("gcodes/a.gcode")).unwrap(), b"G1 X1\nok");
        // Size 0 completes only after a data frame.
        let got = upload(addr, "/sd/z.txt", "0", &[b"q"]).await;
        assert_eq!(got, expect);
        assert_eq!(std::fs::read(sd.path().join("z.txt")).unwrap(), b"q");
    });
}

#[test]
fn upload_path_traversal_rejected() {
    rt().block_on(async {
        let sd = sd_with_www();
        let (addr, _rx) = start(sd.path());
        let got = upload(addr, "/sd/../evil.txt", "1", &[]).await;
        assert!(got.starts_with(&[0x81, 22]));
        assert!(got.ends_with(&CLOSE_FRAME));
        assert!(!sd.path().parent().unwrap().join("evil.txt").exists());
    });
}
