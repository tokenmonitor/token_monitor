//! The JSON-RPC / MCP handler.

mod common;

use common::{FakeSource, sample};
use serde_json::{Value, json};
use tokenmon_mcp::handler::{
    ErrorCode, McpHandler, Reply, SERVER_NAME, SUPPORTED_PROTOCOL_VERSIONS,
};

fn handler() -> McpHandler<FakeSource> {
    McpHandler::new(FakeSource(sample()), "1.16.0")
}

/// Sends `body` and returns the JSON response (panics on `Accepted`).
fn ask(body: &Value) -> Value {
    match handler().handle(body.to_string().as_bytes()) {
        Reply::Json(v) => v,
        Reply::Accepted => panic!("expected a response to {body}"),
    }
}

fn call(name: &str, arguments: &Value) -> Value {
    ask(&json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": { "name": name, "arguments": arguments }
    }))
}

fn error_code(v: &Value) -> i64 {
    v["error"]["code"].as_i64().expect("an error response")
}

/// `initialize` echoes a supported protocol version and announces the tools
/// capability and server identity.
#[test]
fn initialize_negotiates_a_supported_version() {
    for version in SUPPORTED_PROTOCOL_VERSIONS {
        let r = ask(&json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }
        }));
        assert_eq!(r["id"], 1);
        assert_eq!(r["result"]["protocolVersion"], version);
    }
    let r = ask(&json!({ "jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {} }));
    assert_eq!(r["id"], "a");
    assert_eq!(r["result"]["capabilities"]["tools"]["listChanged"], false);
    assert_eq!(r["result"]["serverInfo"]["name"], SERVER_NAME);
    assert_eq!(r["result"]["serverInfo"]["version"], "1.16.0");
    assert!(
        r["result"]["instructions"]
            .as_str()
            .is_some_and(|s| s.contains("best_provider"))
    );
}

/// An unsupported or missing protocol version gets the newest one this
/// server speaks.
#[test]
fn initialize_offers_the_newest_version_otherwise() {
    for params in [
        json!({ "protocolVersion": "1999-01-01" }),
        json!({}),
        json!(null),
    ] {
        let r =
            ask(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params }));
        assert_eq!(
            r["result"]["protocolVersion"],
            SUPPORTED_PROTOCOL_VERSIONS[0]
        );
    }
}

/// Notifications and client responses are accepted with nothing to send.
#[test]
fn notifications_and_responses_are_accepted() {
    let h = handler();
    for body in [
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "method": "tools/call", "params": { "name": "get_quota" } }),
        json!({ "jsonrpc": "2.0", "id": 3, "result": {} }),
        json!({ "jsonrpc": "2.0", "id": 3, "error": { "code": 1, "message": "x" } }),
    ] {
        let reply = h.handle(body.to_string().as_bytes());
        assert_eq!(reply, Reply::Accepted, "{body}");
        assert_eq!(reply.body(), None);
    }
}

/// `ping` answers an empty result.
#[test]
fn ping_answers_empty() {
    let r = ask(&json!({ "jsonrpc": "2.0", "id": 9, "method": "ping" }));
    assert_eq!(r, json!({ "jsonrpc": "2.0", "id": 9, "result": {} }));
}

/// `tools/list` lists the four tools in order.
#[test]
fn tools_list_lists_four_tools() {
    let r = ask(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }));
    let names: Vec<&str> = r["result"]["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert_eq!(
        names,
        [
            "list_providers",
            "get_quota",
            "best_provider",
            "get_history"
        ]
    );
}

/// A body that is not JSON is a parse error with a null id; the reply body is
/// JSON text.
#[test]
fn bad_json_is_a_parse_error() {
    let reply = handler().handle(b"{not json");
    let Reply::Json(v) = &reply else {
        panic!("parse errors are answered")
    };
    assert_eq!(error_code(v), ErrorCode::ParseError.code());
    assert_eq!(v["id"], Value::Null);
    let text = reply.body().expect("a body");
    assert!(text.contains("-32700"));
}

/// Batches, scalars, a wrong jsonrpc version, a missing method and bad ids
/// are invalid requests.
#[test]
fn malformed_requests_are_invalid() {
    for (body, id) in [
        (
            json!([{ "jsonrpc": "2.0", "id": 1, "method": "ping" }]),
            Value::Null,
        ),
        (json!(42), Value::Null),
        (
            json!({ "jsonrpc": "1.0", "id": 5, "method": "ping" }),
            json!(5),
        ),
        (json!({ "id": 5, "method": "ping" }), json!(5)),
        (
            json!({ "jsonrpc": "2.0", "id": null, "method": "ping" }),
            Value::Null,
        ),
        (
            json!({ "jsonrpc": "2.0", "id": [1], "method": "ping" }),
            Value::Null,
        ),
        (json!({ "jsonrpc": "2.0", "id": 5 }), Value::Null),
        (
            json!({ "jsonrpc": "2.0", "id": 5, "method": 3 }),
            Value::Null,
        ),
    ] {
        let r = ask(&body);
        assert_eq!(error_code(&r), ErrorCode::InvalidRequest.code(), "{body}");
        assert_eq!(r["id"], id, "{body}");
    }
}

/// An unknown method is "method not found" with the request's id.
#[test]
fn unknown_methods_are_not_found() {
    let r = ask(&json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/list" }));
    assert_eq!(error_code(&r), ErrorCode::MethodNotFound.code());
    assert_eq!(r["id"], 4);
}

/// A missing or unknown tool name is an invalid-params protocol error.
#[test]
fn unknown_tools_are_invalid_params() {
    let r = ask(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {} }));
    assert_eq!(error_code(&r), ErrorCode::InvalidParams.code());
    let r = ask(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call" }));
    assert_eq!(error_code(&r), ErrorCode::InvalidParams.code());
    let r = call("delete_everything", &json!({}));
    assert_eq!(error_code(&r), ErrorCode::InvalidParams.code());
}

/// Bad arguments come back as a tool error the agent can read, not a protocol
/// error.
#[test]
fn bad_arguments_are_tool_errors() {
    let r = call("get_history", &json!({ "provider": "claude", "days": 99 }));
    assert_eq!(r["result"]["isError"], true);
    let text = r["result"]["content"][0]["text"].as_str().expect("text");
    assert!(text.contains("days"), "{text}");
}

/// `list_providers` returns each provider's state without windows.
#[test]
fn list_providers_omits_windows() {
    let r = call("list_providers", &json!({}));
    let out = &r["result"]["structuredContent"];
    assert_eq!(r["result"]["isError"], false);
    assert_eq!(out["generated_at"], "2026-12-14T12:00:00Z");
    let providers = out["providers"].as_array().expect("providers");
    assert_eq!(providers.len(), 2);
    assert_eq!(providers[0]["provider"], "claude");
    assert_eq!(providers[0]["data_state"], "fresh");
    assert!(providers.iter().all(|p| p.get("windows").is_none()));
}

/// The text content carries the same JSON as `structuredContent`.
#[test]
fn text_content_mirrors_structured_content() {
    let r = call("get_quota", &json!({}));
    let text = r["result"]["content"][0]["text"].as_str().expect("text");
    let parsed: Value = serde_json::from_str(text).expect("text is JSON");
    assert_eq!(parsed, r["result"]["structuredContent"]);
    assert_eq!(r["result"]["content"][0]["type"], "text");
}

/// `get_quota` returns every provider's windows, or only the one asked for.
#[test]
fn get_quota_filters_by_provider() {
    let all = call("get_quota", &json!({}));
    assert_eq!(
        all["result"]["structuredContent"]["providers"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    let one = call("get_quota", &json!({ "provider": "claude" }));
    let providers = &one["result"]["structuredContent"]["providers"];
    assert_eq!(providers.as_array().map(Vec::len), Some(1));
    assert_eq!(providers[0]["windows"][0]["kind"], "five_hour");
    assert_eq!(providers[0]["windows"][1]["remaining_percent"], 40.0);
}

/// Asking for a provider the report lacks is a tool error.
#[test]
fn get_quota_for_an_absent_provider_is_a_tool_error() {
    let r = call("get_quota", &json!({ "provider": "grok" }));
    assert_eq!(r["result"]["isError"], true);
    assert!(
        r["result"]["content"][0]["text"]
            .as_str()
            .is_some_and(|t| t.contains("grok"))
    );
}

/// `best_provider` returns the ranking and echoes the threshold.
#[test]
fn best_provider_ranks() {
    let r = call("best_provider", &json!({ "min_remaining_percent": 50 }));
    let out = &r["result"]["structuredContent"];
    assert_eq!(out["min_remaining_percent"], 50.0);
    let ranking = out["ranking"].as_array().expect("ranking");
    assert_eq!(ranking.len(), 1);
    assert_eq!(ranking[0]["provider"], "chatgpt");
    assert_eq!(ranking[0]["rank"], 1);
    assert_eq!(ranking[0]["binding_window"], "weekly");
}

/// `get_history` returns the asked number of days and per-model usage.
#[test]
fn get_history_returns_days_and_models() {
    let r = call("get_history", &json!({ "provider": "claude", "days": 3 }));
    let out = &r["result"]["structuredContent"];
    assert_eq!(out["provider"], "claude");
    assert_eq!(out["days"].as_array().map(Vec::len), Some(3));
    assert_eq!(out["days"][2]["date"], "2026-12-03");
    assert_eq!(out["models"][0]["model"], "claude-opus-5-5");
}

/// History for a provider with none recorded is a tool error.
#[test]
fn get_history_without_records_is_a_tool_error() {
    let r = call("get_history", &json!({ "provider": "cursor" }));
    assert_eq!(r["result"]["isError"], true);
    assert!(
        r["result"]["content"][0]["text"]
            .as_str()
            .is_some_and(|t| t.contains("cursor"))
    );
}

/// The handler exposes its source.
#[test]
fn the_source_is_reachable() {
    assert_eq!(handler().source().0, sample());
}

/// Deeply nested JSON, as deep as a body under the transport's 64 KiB limit
/// allows, is a parse error and never overflows the stack (the serde_json
/// stack-overflow advisory fixed in 1.0.157).
#[test]
fn deeply_nested_json_is_a_parse_error() {
    let depth = 32 * 1024 - 1;
    for (open, close) in [("[", "]"), ("{\"a\":", "}")] {
        let body = format!("{}1{}", open.repeat(depth), close.repeat(depth));
        let r = match handler().handle(body.as_bytes()) {
            Reply::Json(v) => v,
            Reply::Accepted => panic!("a parse error is answered"),
        };
        assert_eq!(error_code(&r), ErrorCode::ParseError.code());
    }
}

/// A blocked window differs from a missing reading, a disabled provider and an unsupported cadence.
#[test]
fn window_status_is_explicit() {
    use tokenmon_core::ProviderId;
    use tokenmon_mcp::report::ProviderReport;
    let mut disabled = ProviderReport::empty(ProviderId::ChatGpt);
    disabled.enabled = false;
    let source = common::FakeSource(common::report(vec![
        disabled,
        common::fresh(ProviderId::Claude, vec![common::weekly(100.0, 2)]),
        ProviderReport::empty(ProviderId::Cursor),
    ]));
    let handler = tokenmon_mcp::handler::McpHandler::new(source, "test");
    for name in ["list_providers", "get_quota"] {
        let req = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":{}}});
        let Reply::Json(data) = handler.handle(req.to_string().as_bytes()) else {
            panic!("no reply")
        };
        let p = &data["result"]["structuredContent"]["providers"];
        assert_eq!(p[0]["window_status"]["weekly"], "disabled");
        assert_eq!(p[1]["window_status"]["weekly"], "exhausted");
        assert_eq!(p[1]["window_status"]["five_hour"], "missing");
        assert_eq!(p[2]["window_status"]["weekly"], "unsupported");
    }
    let r = call("get_quota", &json!({"provider":"codex"}));
    assert_eq!(
        r["result"]["structuredContent"]["providers"][0]["provider"],
        "chatgpt"
    );
}
