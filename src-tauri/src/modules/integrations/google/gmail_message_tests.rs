use super::*;
use base64::Engine;

fn b64(s: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE.encode(s)
}

fn text_part(mime: &str, body: &str) -> serde_json::Value {
    serde_json::json!({ "mimeType": mime, "filename": "", "body": { "size": body.len(), "data": b64(body.as_bytes()) } })
}

fn message(payload: serde_json::Value) -> String {
    serde_json::json!({
        "id": "18c2f0a1b2",
        "threadId": "18c2f0a1b0",
        "internalDate": "1791280800000",
        "payload": payload,
    })
    .to_string()
}

fn headers() -> serde_json::Value {
    serde_json::json!([
        { "name": "From", "value": "\"Jane Doe\" <Jane@Example.com>" },
        { "name": "To", "value": "\"Lee, Sam\" <sam@x.com>, me@x.com" },
        { "name": "Cc", "value": "Ops <ops@x.com>" },
        { "name": "Subject", "value": "Quarterly   plan" },
        { "name": "Content-Type", "value": "multipart/alternative; boundary=\"b1\"" }
    ])
}

#[test]
fn reads_multipart_alternative_with_both_bodies() {
    let raw = message(serde_json::json!({
        "mimeType": "multipart/alternative",
        "headers": headers(),
        "parts": [text_part("text/plain", "Hello there"), text_part("text/html", "<p>Hello <b>there</b></p>")],
    }));
    let m = parse_full(&raw, "me@x.com").unwrap();
    assert_eq!(m.id, "18c2f0a1b2");
    assert_eq!(m.thread_id, "18c2f0a1b0");
    assert_eq!(m.from_name, "Jane Doe");
    assert_eq!(m.from_addr, "jane@example.com");
    assert_eq!(m.subject, "Quarterly plan");
    assert_eq!(m.date, "2026-10-06T10:00:00Z");
    assert_eq!(m.text.as_deref(), Some("Hello there"));
    assert_eq!(m.html.as_deref(), Some("<p>Hello <b>there</b></p>"));
    assert_eq!(
        m.to,
        vec![
            Address { name: "Lee, Sam".into(), address: "sam@x.com".into() },
            Address { name: "me".into(), address: "me@x.com".into() },
        ]
    );
    assert_eq!(m.cc, vec![Address { name: "Ops".into(), address: "ops@x.com".into() }]);
    assert!(m.attachments.is_empty());
    assert!(!m.truncated);
    assert_eq!(m.link, "https://mail.google.com/mail/u/me@x.com/#inbox/18c2f0a1b0");
}

#[test]
fn reads_nested_mixed_with_an_attachment() {
    let raw = message(serde_json::json!({
        "mimeType": "multipart/mixed",
        "headers": headers(),
        "parts": [
            {
                "mimeType": "multipart/alternative",
                "parts": [text_part("text/plain", "See attached"), text_part("text/html", "<p>See attached</p>")],
            },
            {
                "mimeType": "application/pdf",
                "filename": "plan.pdf",
                "headers": [{ "name": "Content-Disposition", "value": "attachment; filename=\"plan.pdf\"" }],
                "body": { "size": 48213, "attachmentId": "ANGjdJ8x" },
            }
        ],
    }));
    let m = parse_full(&raw, "me@x.com").unwrap();
    assert_eq!(m.text.as_deref(), Some("See attached"));
    assert_eq!(m.html.as_deref(), Some("<p>See attached</p>"));
    assert_eq!(
        m.attachments,
        vec![Attachment {
            filename: "plan.pdf".into(),
            mime_type: "application/pdf".into(),
            size: 48213,
            attachment_id: Some("ANGjdJ8x".into()),
        }]
    );
}

#[test]
fn reads_html_only_and_text_only_messages() {
    let html = message(serde_json::json!({
        "mimeType": "text/html",
        "headers": [{ "name": "From", "value": "news@x.com" }],
        "body": { "size": 12, "data": b64(b"<h1>News</h1>") },
    }));
    let m = parse_full(&html, "me@x.com").unwrap();
    assert_eq!(m.html.as_deref(), Some("<h1>News</h1>"));
    assert_eq!(m.text, None);
    assert_eq!(m.subject, "(no subject)");
    assert!(m.to.is_empty());

    let text = message(serde_json::json!({
        "mimeType": "text/plain",
        "headers": [{ "name": "From", "value": "bob@x.com" }, { "name": "Subject", "value": "Hi" }],
        "body": { "size": 9, "data": b64(b"Line one\nLine two") },
    }));
    let m = parse_full(&text, "me@x.com").unwrap();
    assert_eq!(m.text.as_deref(), Some("Line one\nLine two"));
    assert_eq!(m.html, None);
    assert_eq!(m.from_name, "bob");
}

#[test]
fn decodes_declared_charsets_and_tolerates_missing_parts() {
    // "café" in ISO-8859-1.
    let latin1 = message(serde_json::json!({
        "mimeType": "text/plain",
        "headers": [{ "name": "Content-Type", "value": "text/plain; charset=\"ISO-8859-1\"" }],
        "body": { "size": 4, "data": b64(&[0x63, 0x61, 0x66, 0xE9]) },
    }));
    assert_eq!(parse_full(&latin1, "me@x.com").unwrap().text.as_deref(), Some("café"));

    let bad_utf8 = message(serde_json::json!({
        "mimeType": "text/plain",
        "body": { "size": 2, "data": b64(&[0x61, 0xFF]) },
    }));
    assert_eq!(parse_full(&bad_utf8, "me@x.com").unwrap().text.as_deref(), Some("a\u{FFFD}"));

    let empty = r#"{"id":"a1","threadId":"t1"}"#;
    let m = parse_full(empty, "me@x.com").unwrap();
    assert_eq!((m.html, m.text), (None, None));
    assert!(m.attachments.is_empty());
}

#[test]
fn falls_back_to_the_date_header() {
    assert_eq!(message_date(None, Some("Tue, 6 Oct 2026 12:00:00 +0200")), "2026-10-06T10:00:00Z");
    assert_eq!(message_date(Some("1791280800000"), Some("garbage")), "2026-10-06T10:00:00Z");
}

#[test]
fn splits_addresses_outside_quotes() {
    let got = split_addresses("\"Doe, Jane\" <jane@x.com>, bob@y.com, undisclosed-recipients:;");
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].name, "Doe, Jane");
    assert_eq!(got[1].address, "bob@y.com");
}
