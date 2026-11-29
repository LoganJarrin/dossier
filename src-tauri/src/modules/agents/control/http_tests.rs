use super::*;
use std::net::{IpAddr, Ipv4Addr};

const PORT: u16 = 4567;
const TOKEN: &str = "0123456789abcdef0123456789abcdef";
const LOOPBACK: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn req(headers: &[(&str, &str)]) -> Request {
    Request {
        method: "GET".into(),
        path: "/v1/threads".into(),
        headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        ..Default::default()
    }
}

fn authed(extra: &[(&str, &str)]) -> Request {
    let bearer = format!("Bearer {TOKEN}");
    let mut h = vec![("host", "127.0.0.1:4567"), ("authorization", bearer.as_str())];
    h.extend_from_slice(extra);
    req(&h)
}

fn status(r: Result<(), Response>) -> u16 {
    r.err().map_or(200, |e| e.status)
}

#[test]
fn the_right_token_from_loopback_passes() {
    assert_eq!(status(gate(LOOPBACK, &authed(&[]), PORT, TOKEN)), 200);
    let lower = req(&[("host", "localhost:4567"), ("authorization", format!("bearer {TOKEN}").as_str())]);
    assert_eq!(status(gate(LOOPBACK, &lower, PORT, TOKEN)), 200);
}

#[test]
fn missing_or_wrong_token_is_401() {
    let none = req(&[("host", "127.0.0.1:4567")]);
    let r = gate(LOOPBACK, &none, PORT, TOKEN).unwrap_err();
    assert_eq!(r.status, 401);
    assert!(r.headers.iter().any(|(k, v)| *k == "WWW-Authenticate" && v == "Bearer"));
    let wrong = req(&[("host", "127.0.0.1:4567"), ("authorization", "Bearer 0123456789abcdef0123456789abcdee")]);
    assert_eq!(status(gate(LOOPBACK, &wrong, PORT, TOKEN)), 401);
    let short = req(&[("host", "127.0.0.1:4567"), ("authorization", "Bearer 0123")]);
    assert_eq!(status(gate(LOOPBACK, &short, PORT, TOKEN)), 401);
    let basic = req(&[("host", "127.0.0.1:4567"), ("authorization", format!("Basic {TOKEN}").as_str())]);
    assert_eq!(status(gate(LOOPBACK, &basic, PORT, TOKEN)), 401);
    // No token configured: nothing gets in.
    let empty = req(&[("host", "127.0.0.1:4567"), ("authorization", "Bearer ")]);
    assert_eq!(status(gate(LOOPBACK, &empty, PORT, "")), 401);
}

#[test]
fn browsers_are_refused_even_with_the_token() {
    assert_eq!(status(gate(LOOPBACK, &authed(&[("origin", "https://evil.example")]), PORT, TOKEN)), 403);
    assert_eq!(status(gate(LOOPBACK, &authed(&[("origin", "null")]), PORT, TOKEN)), 403);
    assert_eq!(status(gate(LOOPBACK, &authed(&[("sec-fetch-mode", "cors")]), PORT, TOKEN)), 200);
    let rebound = req(&[("host", "evil.example:4567"), ("authorization", format!("Bearer {TOKEN}").as_str())]);
    assert_eq!(status(gate(LOOPBACK, &rebound, PORT, TOKEN)), 403);
    let other_port = req(&[("host", "127.0.0.1:80"), ("authorization", format!("Bearer {TOKEN}").as_str())]);
    assert_eq!(status(gate(LOOPBACK, &other_port, PORT, TOKEN)), 403);
}

#[test]
fn non_loopback_peers_are_refused() {
    let lan = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20));
    assert_eq!(status(gate(lan, &authed(&[]), PORT, TOKEN)), 403);
    assert_eq!(status(gate("::1".parse().unwrap(), &authed(&[]), PORT, TOKEN)), 200);
}

#[test]
fn constant_time_eq_matches_plain_equality() {
    assert!(constant_time_eq(b"abc", b"abc"));
    assert!(!constant_time_eq(b"abc", b"abd"));
    assert!(!constant_time_eq(b"abc", b"abcd"));
    assert!(constant_time_eq(b"", b""));
}

#[test]
fn head_parsing_keeps_headers_and_query() {
    let (r, len) = parse_head("POST /v1/threads/abc/wait?timeout=30&x=1 HTTP/1.1\r\nHost: 127.0.0.1:1\r\nContent-Length: 12\r\nAccept: text/plain").unwrap();
    assert_eq!(len, 12);
    assert_eq!(r.method, "POST");
    assert_eq!(r.path, "/v1/threads/abc/wait");
    assert_eq!(r.param("timeout"), Some("30"));
    assert_eq!(r.param("y"), None);
    assert_eq!(r.header("host"), Some("127.0.0.1:1"));
    assert!(r.wants_text());
    assert_eq!(parse_head("GET / HTTP/1.1\r\nTransfer-Encoding: chunked").unwrap_err(), ReadError::Malformed);
    assert_eq!(parse_head("GET / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2").unwrap_err(), ReadError::Malformed);
    assert_eq!(parse_head("GET http://x/ HTTP/1.1").unwrap_err(), ReadError::Malformed);
    assert_eq!(parse_head("garbage").unwrap_err(), ReadError::Malformed);
}

#[tokio::test]
async fn bodies_over_1_mb_are_refused_from_the_declared_length() {
    let head = format!("POST /v1/threads HTTP/1.1\r\nHost: 127.0.0.1:{PORT}\r\nContent-Length: {}\r\n\r\n{{", MAX_BODY + 1);
    let mut input = head.as_bytes();
    let e = read_request(&mut input, READ_TIMEOUT).await.unwrap_err();
    assert_eq!(e, ReadError::TooLarge);
    assert_eq!(read_error_response(e).unwrap().status, 413);
}

#[tokio::test]
async fn huge_heads_are_refused() {
    let head = format!("GET / HTTP/1.1\r\nX-Pad: {}", "a".repeat(MAX_HEAD + 10));
    let mut input = head.as_bytes();
    assert_eq!(read_request(&mut input, READ_TIMEOUT).await.unwrap_err(), ReadError::TooLarge);
}

#[tokio::test]
async fn a_whole_request_is_read() {
    let raw = "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:4567\r\nContent-Length: 7\r\n\r\n{\"a\":1}";
    let mut input = raw.as_bytes();
    let r = read_request(&mut input, READ_TIMEOUT).await.unwrap();
    assert_eq!(r.body, "{\"a\":1}");
    let short = "POST /mcp HTTP/1.1\r\nContent-Length: 9\r\n\r\n{}";
    let mut input = short.as_bytes();
    assert_eq!(read_request(&mut input, READ_TIMEOUT).await.unwrap_err(), ReadError::Malformed);
    let extra = "POST /mcp HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}GET / HTTP/1.1\r\n\r\n";
    let mut input = extra.as_bytes();
    assert_eq!(read_request(&mut input, READ_TIMEOUT).await.unwrap_err(), ReadError::Malformed);
    let mut nothing: &[u8] = b"";
    assert_eq!(read_request(&mut nothing, READ_TIMEOUT).await.unwrap_err(), ReadError::Gone);
}

#[test]
fn responses_render_with_length_and_no_store() {
    let r = render(&Response::text(401, "no").with_header("WWW-Authenticate", "Bearer"));
    assert!(r.starts_with("HTTP/1.1 401 Unauthorized\r\n"));
    assert!(r.contains("Content-Length: 2\r\n"));
    assert!(r.contains("Cache-Control: no-store\r\n"));
    assert!(r.contains("WWW-Authenticate: Bearer\r\n"));
    assert!(r.ends_with("\r\n\r\nno"));
}
