//! The control API's HTTP/1.1: one request per connection, read whole with
//! a deadline, then checked by `gate` before anything else looks at it.
//! Stricter than `hooks_http` (which only Dossier's own runs call): it keeps
//! the headers, caps the head and the body, and refuses chunked bodies.

use std::net::IpAddr;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt};

/// Largest request body (a prompt is at most 60k characters).
pub const MAX_BODY: usize = 1024 * 1024;
/// Largest request line plus headers.
pub const MAX_HEAD: usize = 16 * 1024;
/// The whole request must arrive within this, so a slow client can't hold a connection.
pub const READ_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    pub method: String,
    /// The path without its query string.
    pub path: String,
    pub query: String,
    /// Names lowercased, in arrival order.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// A query parameter, as sent (values here are numbers and plain names).
    pub fn param(&self, key: &str) -> Option<&str> {
        self.query.split('&').filter_map(|kv| kv.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| v)
    }

    /// The CLI asks for plain text; everything else gets JSON.
    pub fn wants_text(&self) -> bool {
        self.header("accept").is_some_and(|a| a.contains("text/plain"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ReadError {
    Malformed,
    TooLarge,
    /// Closed or too slow; nothing is sent back.
    Gone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: String,
    pub headers: Vec<(&'static str, String)>,
}

impl Response {
    pub fn json(status: u16, v: &Value) -> Self {
        Response { status, content_type: "application/json", body: v.to_string(), headers: Vec::new() }
    }

    pub fn text(status: u16, body: impl Into<String>) -> Self {
        Response { status, content_type: "text/plain; charset=utf-8", body: body.into(), headers: Vec::new() }
    }

    pub fn empty(status: u16) -> Self {
        Response { status, content_type: "application/json", body: String::new(), headers: Vec::new() }
    }

    /// `{"error": {"code", "message"}}`.
    pub fn error(status: u16, code: &str, message: &str) -> Self {
        Self::json(status, &serde_json::json!({ "error": { "code": code, "message": message } }))
    }

    pub fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

/// Split a request head into the request (no body yet) and its body length.
pub fn parse_head(head: &str) -> Result<(Request, usize), ReadError> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next().ok_or(ReadError::Malformed)?.split(' ');
    let (method, target, version) = (first.next(), first.next(), first.next());
    let (Some(method), Some(target), Some(version)) = (method, target, version) else { return Err(ReadError::Malformed) };
    if first.next().is_some() || !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return Err(ReadError::Malformed);
    }
    let mut headers = Vec::new();
    for line in lines {
        let (k, v) = line.split_once(':').ok_or(ReadError::Malformed)?;
        headers.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
    }
    if headers.iter().any(|(k, _)| k == "transfer-encoding") {
        return Err(ReadError::Malformed);
    }
    let lengths: Vec<&str> = headers.iter().filter(|(k, _)| k == "content-length").map(|(_, v)| v.as_str()).collect();
    let len = match lengths.as_slice() {
        [] => 0,
        [one] => one.parse::<usize>().map_err(|_| ReadError::Malformed)?,
        _ => return Err(ReadError::Malformed),
    };
    if len > MAX_BODY {
        return Err(ReadError::TooLarge);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let req = Request { method: method.to_string(), path: path.to_string(), query: query.to_string(), headers, body: String::new() };
    Ok((req, len))
}

async fn read_inner<R: AsyncRead + Unpin>(r: &mut R) -> Result<Request, ReadError> {
    let mut buf: Vec<u8> = Vec::with_capacity(8 * 1024);
    let mut chunk = [0u8; 16 * 1024];
    let mut parsed: Option<(Request, usize, usize)> = None;
    loop {
        if let Some((_, body_start, len)) = &parsed {
            if buf.len() >= body_start + len {
                break;
            }
        }
        let n = r.read(&mut chunk).await.map_err(|_| ReadError::Gone)?;
        if n == 0 {
            return Err(if parsed.is_some() || !buf.is_empty() { ReadError::Malformed } else { ReadError::Gone });
        }
        buf.extend_from_slice(&chunk[..n]);
        if parsed.is_none() {
            match buf.windows(4).position(|w| w == b"\r\n\r\n") {
                Some(end) => {
                    let head = std::str::from_utf8(&buf[..end]).map_err(|_| ReadError::Malformed)?;
                    let (req, len) = parse_head(head)?;
                    parsed = Some((req, end + 4, len));
                }
                None if buf.len() > MAX_HEAD => return Err(ReadError::TooLarge),
                None => {}
            }
        }
        if let Some((_, body_start, len)) = &parsed {
            if buf.len() > body_start + len {
                // Bytes past the declared body: not one request per connection.
                return Err(ReadError::Malformed);
            }
        }
    }
    let (mut req, body_start, len) = parsed.ok_or(ReadError::Malformed)?;
    req.body = String::from_utf8(buf[body_start..body_start + len].to_vec()).map_err(|_| ReadError::Malformed)?;
    Ok(req)
}

/// Read one request within `READ_TIMEOUT`.
pub async fn read_request<R: AsyncRead + Unpin>(r: &mut R, timeout: Duration) -> Result<Request, ReadError> {
    tokio::time::timeout(timeout, read_inner(r)).await.unwrap_or(Err(ReadError::Gone))
}

pub fn read_error_response(e: ReadError) -> Option<Response> {
    match e {
        ReadError::Malformed => Some(Response::error(400, "bad_request", "malformed request")),
        ReadError::TooLarge => Some(Response::error(413, "too_large", "request bodies are capped at 1 MB")),
        ReadError::Gone => None,
    }
}

/// Equal-length byte strings compared without an early exit.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let diff = a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(diff) == 0
}

/// The Host header a local client sends for this listener.
fn host_ok(host: &str, port: u16) -> bool {
    [format!("127.0.0.1:{port}"), format!("localhost:{port}"), format!("[::1]:{port}")].iter().any(|h| h.eq_ignore_ascii_case(host))
}

/// Everything a request must pass before routing: a loopback peer, no
/// browser (an `Origin` header, or a Host that isn't this listener, which
/// DNS rebinding would show), and the bearer token. `Sec-Fetch-*` is not
/// refused: Node's fetch (which MCP clients use) sends it too.
pub fn gate(peer: IpAddr, req: &Request, port: u16, token: &str) -> Result<(), Response> {
    if !peer.is_loopback() {
        return Err(Response::error(403, "forbidden", "the local API answers this Mac only"));
    }
    if req.header("origin").is_some() {
        return Err(Response::error(403, "forbidden", "browser requests are refused"));
    }
    if !req.header("host").is_some_and(|h| host_ok(h, port)) {
        return Err(Response::error(403, "forbidden", "unexpected Host header"));
    }
    let presented = req.header("authorization").and_then(|v| {
        let (scheme, rest) = v.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bearer").then(|| rest.trim())
    });
    let ok = !token.is_empty() && presented.is_some_and(|p| constant_time_eq(p.as_bytes(), token.as_bytes()));
    if !ok {
        return Err(Response::error(401, "unauthorized", "missing or wrong bearer token").with_header("WWW-Authenticate", "Bearer"));
    }
    Ok(())
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

pub fn render(r: &Response) -> String {
    let mut extra = String::new();
    for (k, v) in &r.headers {
        extra.push_str(&format!("{k}: {v}\r\n"));
    }
    format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n{extra}Connection: close\r\n\r\n{}",
        r.status,
        reason_phrase(r.status),
        r.content_type,
        r.body.len(),
        r.body
    )
}

#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
