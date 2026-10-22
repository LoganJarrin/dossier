use super::*;
use serde_json::json;

fn reply(v: Value) -> Value {
    match route(&v) {
        Step::Reply(r) => r,
        other => panic!("expected a reply, got {other:?}"),
    }
}

#[test]
fn initialize_echoes_protocol_and_names_the_server() {
    let r = reply(json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"claude-code"}}}));
    assert_eq!(r["id"], 0);
    assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(r["result"]["serverInfo"]["name"], "dossier");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    let r = reply(json!({"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"x; y"}}));
    assert_eq!(r["result"]["protocolVersion"], LATEST_PROTOCOL);
}

#[test]
fn notifications_get_no_reply() {
    assert_eq!(route(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})), Step::NoReply);
    assert_eq!(route(&json!({"jsonrpc":"2.0","id":1,"result":{}})), Step::NoReply);
}

#[test]
fn tools_list_and_ping() {
    let r = reply(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}));
    let tools = r["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "request_help");
    assert_eq!(tools[0]["inputSchema"]["required"], json!(["action", "reason"]));
    assert!(tools[0]["inputSchema"]["properties"]["action"]["enum"].as_array().unwrap().iter().any(|a| a == "local_preview"));
    assert_eq!(reply(json!({"jsonrpc":"2.0","id":3,"method":"ping"}))["result"], json!({}));
}

#[test]
fn tool_calls_and_errors() {
    let call = route(&json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"request_help","arguments":{"action":"question","reason":"?"}}}));
    assert_eq!(call, Step::CallTool { id: json!(4), args: json!({"action":"question","reason":"?"}) });
    let r = reply(json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"other"}}));
    assert_eq!(r["error"]["code"], INVALID_PARAMS);
    let r = reply(json!({"jsonrpc":"2.0","id":6,"method":"sampling/createMessage"}));
    assert_eq!(r["error"]["code"], METHOD_NOT_FOUND);
    let r = reply(json!({"id":7,"method":"ping"}));
    assert_eq!(r["error"]["code"], INVALID_REQUEST);
    assert_eq!(tool_text("hi", true), json!({"content":[{"type":"text","text":"hi"}],"isError":true}));
}
