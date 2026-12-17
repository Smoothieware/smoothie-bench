//! WebSocket handshake, frame codec and the connection loop for `/command` and `/upload`.

use super::http::{Head, WsKind};
use super::upload::Upload;
use super::{ConsoleId, ConsoleOutput, NetEvent, OutFrame};
use base64::Engine;
use sha1::{Digest, Sha1};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;

static NEXT_CONSOLE: AtomicU64 = AtomicU64::new(1);

/// The close frame the firmware sends (status 1000).
pub const CLOSE_FRAME: [u8; 4] = [0x88, 0x02, 0x03, 0xe8];

/// Largest client payload accepted (sanity bound; the firmware's buffers are far smaller).
const MAX_PAYLOAD: u64 = 16 * 1024 * 1024;

/// `Sec-WebSocket-Accept` value for a client key.
pub fn accept_key(key: &str) -> String {
    let mut h = Sha1::new();
    h.update(key.as_bytes());
    h.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64::engine::general_purpose::STANDARD.encode(h.finalize())
}

/// Encodes an unmasked FIN frame. Payloads of 65536 bytes or more use the 10-byte header (divergence: the
/// firmware cannot send them at all).
pub fn encode_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x80 | opcode);
    let len = payload.len();
    if len < 126 {
        out.push(len as u8);
    } else if len < 65536 {
        out.push(126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

/// One decoded client frame.
#[derive(Debug, PartialEq, Eq)]
pub struct Frame {
    /// FIN bit.
    pub fin: bool,
    /// Opcode.
    pub opcode: u8,
    /// Unmasked payload.
    pub payload: Vec<u8>,
}

/// Tries to take one frame off the front of `buf`; `Err(())` for an oversized frame.
pub fn decode_frame(buf: &mut Vec<u8>) -> Result<Option<Frame>, ()> {
    if buf.len() < 2 {
        return Ok(None);
    }
    let masked = buf[1] & 0x80 != 0;
    let (len, mut pos) = match buf[1] & 0x7f {
        126 if buf.len() >= 4 => (u64::from(u16::from_be_bytes([buf[2], buf[3]])), 4),
        127 if buf.len() >= 10 => (u64::from_be_bytes(buf[2..10].try_into().unwrap_or([0; 8])), 10),
        126 | 127 => return Ok(None),
        n => (u64::from(n), 2),
    };
    if len > MAX_PAYLOAD {
        return Err(());
    }
    let len = len as usize;
    let mask_len = if masked { 4 } else { 0 };
    if buf.len() < pos + mask_len + len {
        return Ok(None);
    }
    let mask: [u8; 4] = if masked { [buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]] } else { [0; 4] };
    pos += mask_len;
    let mut payload = buf[pos..pos + len].to_vec();
    if masked {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
    }
    let frame = Frame { fin: buf[0] & 0x80 != 0, opcode: buf[0] & 0x0f, payload };
    buf.drain(..pos + len);
    Ok(Some(frame))
}

/// Completes the handshake and runs the connection until it closes. `buf` holds bytes already read after the head.
pub async fn serve(
    mut stream: TcpStream,
    mut buf: Vec<u8>,
    head: &Head,
    kind: WsKind,
    sd_root: &Path,
    events: mpsc::UnboundedSender<NetEvent>,
) -> std::io::Result<()> {
    let key = head.header("Sec-WebSocket-Key").unwrap_or("");
    let reply = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept_key(key)
    );
    stream.write_all(reply.as_bytes()).await?;

    let (tx, mut rx) = mpsc::unbounded_channel::<OutFrame>();
    let mut console: Option<ConsoleId> = None;
    let mut upload = None;
    match kind {
        WsKind::Command => {
            let id = NEXT_CONSOLE.fetch_add(1, Ordering::Relaxed);
            console = Some(id);
            let _ = events.send(NetEvent::Opened { console: id, output: ConsoleOutput::new(tx.clone()) });
        }
        WsKind::Upload => upload = Some(Upload::new(sd_root)),
    }
    let result = run(&mut stream, &mut buf, &mut rx, console, upload, &events).await;
    if let Some(id) = console {
        let _ = events.send(NetEvent::Closed { console: id });
    }
    drop(tx);
    result
}

async fn send_out(stream: &mut TcpStream, frame: OutFrame) -> std::io::Result<bool> {
    match frame {
        OutFrame::Text(bytes) => {
            stream.write_all(&encode_frame(0x1, &bytes)).await?;
            Ok(true)
        }
        OutFrame::Close => {
            stream.write_all(&CLOSE_FRAME).await?;
            Ok(false)
        }
    }
}

async fn run(
    stream: &mut TcpStream,
    buf: &mut Vec<u8>,
    rx: &mut mpsc::UnboundedReceiver<OutFrame>,
    console: Option<ConsoleId>,
    mut upload: Option<Upload>,
    events: &mpsc::UnboundedSender<NetEvent>,
) -> std::io::Result<()> {
    let mut message: Vec<u8> = Vec::new();
    let mut in_message = false;
    loop {
        loop {
            let frame = match decode_frame(buf) {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(()) => return Ok(()),
            };
            let complete = match frame.opcode {
                0x8 => {
                    stream.write_all(&CLOSE_FRAME).await?;
                    return Ok(());
                }
                0x9 => {
                    stream.write_all(&encode_frame(0xA, &frame.payload)).await?;
                    continue;
                }
                0xA => continue,
                0x1 | 0x2 => {
                    message.clear();
                    message.extend_from_slice(&frame.payload);
                    in_message = !frame.fin;
                    frame.fin
                }
                0x0 if in_message => {
                    message.extend_from_slice(&frame.payload);
                    in_message = !frame.fin;
                    frame.fin
                }
                _ => return Ok(()),
            };
            if !complete {
                continue;
            }
            let data = std::mem::take(&mut message);
            if let Some(id) = console {
                let _ = events.send(NetEvent::Input { console: id, bytes: data });
            } else if let Some(up) = upload.as_mut() {
                for out in up.on_frame(&data) {
                    if !send_out(stream, out).await? {
                        return Ok(());
                    }
                }
            }
        }
        tokio::select! {
            n = stream.read_buf(buf) => {
                if n? == 0 {
                    return Ok(());
                }
            }
            out = rx.recv() => {
                match out {
                    Some(out) => {
                        if !send_out(stream, out).await? {
                            return Ok(());
                        }
                    }
                    None => return Ok(()),
                }
            }
        }
    }
}
