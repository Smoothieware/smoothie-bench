//! Accept loops and the per-connection driver: HTTP request parsing with keep-alive, then either static files or
//! a WebSocket upgrade to `/command` or `/upload`.

use super::http::{self, Head, Parsed};
use super::websocket;
use super::NetEvent;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

/// Serves HTTP and the WebSockets on every listener until the process ends. `sd_root` is the board's SD folder
/// (the firmware's `/sd`); static files come from `sd_root/www`, uploads are written relative to it (a path
/// beginning `/sd/` maps into `sd_root`). Must be called inside a tokio runtime; spawns one task per listener
/// and per connection and returns at once.
pub fn spawn_servers(
    listeners: Vec<std::net::TcpListener>,
    sd_root: PathBuf,
    events: mpsc::UnboundedSender<NetEvent>,
) {
    let sd_root = Arc::new(sd_root);
    for std_listener in listeners {
        if let Err(e) = std_listener.set_nonblocking(true) {
            eprintln!("fastboard net: set_nonblocking failed: {e}");
            continue;
        }
        let listener = match TcpListener::from_std(std_listener) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("fastboard net: listener registration failed: {e}");
                continue;
            }
        };
        let (sd_root, events) = (sd_root.clone(), events.clone());
        tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let _ = stream.set_nodelay(true);
                        let (sd_root, events) = (sd_root.clone(), events.clone());
                        tokio::spawn(async move {
                            let _ = serve_connection(stream, &sd_root, events).await;
                        });
                    }
                    Err(e) => {
                        eprintln!("fastboard net: accept failed: {e}");
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
        });
    }
    drop(events);
}

/// Largest request head accepted before the connection is dropped.
const MAX_HEAD: usize = 32 * 1024;

async fn serve_connection(
    mut stream: TcpStream,
    sd_root: &std::path::Path,
    events: mpsc::UnboundedSender<NetEvent>,
) -> std::io::Result<()> {
    let mut buf: Vec<u8> = Vec::with_capacity(2048);
    loop {
        let head: Head = loop {
            match http::parse_head(&buf) {
                Parsed::Complete(head) => break head,
                Parsed::Partial if buf.len() < MAX_HEAD => {}
                // Parse error (or absurd head): close without a reply, like the firmware.
                Parsed::Partial | Parsed::Error => return Ok(()),
            }
            if stream.read_buf(&mut buf).await? == 0 {
                return Ok(());
            }
        };
        buf.drain(..head.consumed);
        if let Some(kind) = head.websocket_target() {
            return websocket::serve(stream, buf, &head, kind, sd_root, events).await;
        }
        if head.upgrade_requested() {
            // Upgrade to some other URL (or a bad upgrade): firmware answers and closes.
            let reply = if head.is_ws_url() { http::reply(400, 0) } else { http::reply(404, 0) };
            stream.write_all(&reply).await?;
            return Ok(());
        }
        // Skip a request body (the firmware's parser would consume it as part of the request).
        let mut to_skip = head.content_length;
        while to_skip > 0 {
            if buf.is_empty() && stream.read_buf(&mut buf).await? == 0 {
                return Ok(());
            }
            let n = to_skip.min(buf.len());
            buf.drain(..n);
            to_skip -= n;
        }
        let out = http::respond(&head, sd_root);
        stream.write_all(&out).await?;
    }
}
