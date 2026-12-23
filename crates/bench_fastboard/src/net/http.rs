//! HTTP/1.1 request parsing and static-file replies, byte-for-byte as the firmware's server writes them.

use std::path::{Path, PathBuf};

/// A parsed request head.
#[derive(Debug)]
pub struct Head {
    /// Bytes of the head including the blank line.
    pub consumed: usize,
    /// Method as sent.
    pub method: String,
    /// Request target, not decoded, query kept.
    pub url: String,
    /// Headers in order, names as sent.
    pub headers: Vec<(String, String)>,
    /// Declared body length.
    pub content_length: usize,
}

/// Which WebSocket service an upgrade targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WsKind {
    /// `/command`.
    Command,
    /// `/upload`.
    Upload,
}

/// Result of [`parse_head`].
#[derive(Debug)]
pub enum Parsed {
    /// A full head.
    Complete(Head),
    /// More bytes needed.
    Partial,
    /// Malformed.
    Error,
}

impl Head {
    /// Header value by name. Divergence from the firmware (case-sensitive lookup): lower-case names are accepted
    /// too, because browsers and Node clients may send them.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// The request carries an `Upgrade` header.
    pub fn upgrade_requested(&self) -> bool {
        self.header("Upgrade").is_some()
    }

    /// URL is exactly `/command` or `/upload`.
    pub fn is_ws_url(&self) -> bool {
        self.url == "/command" || self.url == "/upload"
    }

    /// A valid WebSocket upgrade: GET, known URL, `Upgrade: websocket`, key present.
    pub fn websocket_target(&self) -> Option<WsKind> {
        let ok = self.method == "GET"
            && self.header("Upgrade").is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
            && self.header("Sec-WebSocket-Key").is_some();
        if !ok {
            return None;
        }
        match self.url.as_str() {
            "/command" => Some(WsKind::Command),
            "/upload" => Some(WsKind::Upload),
            _ => None,
        }
    }
}

/// Parses one request head from the start of `buf`.
pub fn parse_head(buf: &[u8]) -> Parsed {
    let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Parsed::Partial;
    };
    let Ok(text) = std::str::from_utf8(&buf[..end]) else {
        return Parsed::Error;
    };
    let mut lines = text.split("\r\n");
    let mut parts = lines.next().unwrap_or("").split(' ');
    let (Some(method), Some(url), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Parsed::Error;
    };
    if method.is_empty() || url.is_empty() || !version.starts_with("HTTP/") {
        return Parsed::Error;
    }
    let mut headers = Vec::new();
    for line in lines {
        let Some((k, v)) = line.split_once(':') else {
            return Parsed::Error;
        };
        headers.push((k.trim().to_string(), v.trim().to_string()));
    }
    let content_length = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.parse().ok())
        .unwrap_or(0);
    Parsed::Complete(Head {
        consumed: end + 4,
        method: method.to_string(),
        url: url.to_string(),
        headers,
        content_length,
    })
}

fn status_text(code: u16) -> &'static str {
    match code {
        200 => "OK",
        204 => "No content",
        400 => "Bad request",
        401 => "Authorization Required",
        404 => "Not Found",
        410 => "Done",
        412 => "Precondition Failed",
        500 => "Internal Server Error",
        _ => "Unknown",
    }
}

/// Header block of a reply: `Content-Type: text/html` (use [`reply_typed`] for files).
pub fn reply(code: u16, length: usize) -> Vec<u8> {
    reply_typed(code, "text/html", length)
}

/// Header block with an explicit content type.
pub fn reply_typed(code: u16, content_type: &str, length: usize) -> Vec<u8> {
    format!(
        "HTTP/1.1 {code} {}\r\nContent-Type: {content_type}\r\nConnection: keep-alive\r\nContent-Length: {length}\r\n\r\n",
        status_text(code)
    )
    .into_bytes()
}

/// Content type by extension (last dot after the last slash, case-insensitive; default `text/html`).
pub fn content_type(url: &str) -> &'static str {
    let name = url.rsplit('/').next().unwrap_or("");
    let Some((_, ext)) = name.rsplit_once('.') else {
        return "text/html";
    };
    match ext.to_ascii_lowercase().as_str() {
        "css" => "text/css",
        "js" => "text/javascript",
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "gif" => "image/gif",
        "txt" => "text/plain",
        "mp3" => "audio/mpeg3",
        "wav" => "audio/wav",
        "flac" => "audio/ogg",
        "pdf" => "application/pdf",
        "ttf" | "ttc" => "application/x-font-ttf",
        _ => "text/html",
    }
}

/// Maps a URL to a file under `sd_root/www` like the host build's `resolve_fatfs_path` on `/sd/www<url>`: `/`
/// and `\` separate components, `.` is skipped, and `..` (always after `www`), `:` or a control character
/// make the open fail (404).
pub fn resolve(url: &str, sd_root: &Path) -> Option<PathBuf> {
    let url = if url == "/" { "/index.html" } else { url };
    if !url.starts_with('/') {
        return None;
    }
    let mut path = sd_root.join("www");
    for part in url.split(['/', '\\']).filter(|p| !p.is_empty()) {
        if part.bytes().any(|c| c < b' ' || c == b':') || part == ".." {
            return None;
        }
        if part != "." {
            path.push(part);
        }
    }
    Some(path)
}

/// Full reply (head and body) to a non-upgrade request.
pub fn respond(head: &Head, sd_root: &Path) -> Vec<u8> {
    if head.method != "GET" {
        return reply(400, 0);
    }
    let Some(path) = resolve(&head.url, sd_root) else {
        return reply(404, 0);
    };
    match std::fs::read(&path) {
        Ok(body) => {
            let url = if head.url == "/" { "/index.html" } else { head.url.as_str() };
            let mut out = reply_typed(200, content_type(url), body.len());
            out.extend_from_slice(&body);
            out
        }
        Err(_) => reply(404, 0),
    }
}
