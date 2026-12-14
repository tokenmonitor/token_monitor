//! Invariants: `McpHandler::handle` never panics on any request body; a reply
//! is either `Accepted` (only for a JSON object with `jsonrpc: "2.0"` that is
//! a notification or a client response) or one JSON-RPC 2.0 response with a
//! string, number or null id and exactly one of `result` and `error`; error
//! codes are the four the handler uses; every `tools/call` result has a text
//! content block and a boolean `isError`; the body text re-parses to the
//! same value.
#![no_main]

use chrono::{DateTime, NaiveDate, Utc};
use libfuzzer_sys::fuzz_target;
use serde_json::Value;
use tokenmon_core::ProviderId;
use tokenmon_mcp::handler::{McpHandler, Reply, ReportSource};
use tokenmon_mcp::report::{
    DataState, HistoryDay, ProviderHistory, ProviderReport, QuotaReport, QuotaWindow, WindowKind,
};

struct Source;

impl ReportSource for Source {
    fn quota(&self) -> QuotaReport {
        QuotaReport {
            generated_at: DateTime::<Utc>::UNIX_EPOCH,
            providers: vec![ProviderReport {
                data_state: DataState::Fresh,
                windows: vec![
                    QuotaWindow::new(WindowKind::FiveHour, 30.0),
                    QuotaWindow::new(WindowKind::Weekly, 60.0).in_pool("p"),
                ],
                ..ProviderReport::empty(ProviderId::Claude)
            }],
        }
    }

    fn history(&self, provider: ProviderId, days: u32) -> Option<ProviderHistory> {
        assert!((1..=30).contains(&days), "days validated before the source");
        (provider == ProviderId::Claude).then(|| ProviderHistory {
            provider,
            days: vec![HistoryDay {
                date: NaiveDate::MIN,
                used_percent: Some(1.0),
                tokens: None,
                cost_usd: None,
            }],
            models: vec![],
        })
    }
}

fn is_accepted_shape(body: &[u8]) -> bool {
    let Ok(Value::Object(m)) = serde_json::from_slice::<Value>(body) else {
        return false;
    };
    m.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
        && (m.get("method").is_some_and(Value::is_string) && !m.contains_key("id")
            || !m.get("method").is_some_and(Value::is_string)
                && (m.contains_key("result") || m.contains_key("error")))
}

fuzz_target!(|data: &[u8]| {
    let handler = McpHandler::new(Source, "0.0.0");
    match handler.handle(data) {
        Reply::Accepted => assert!(is_accepted_shape(data)),
        reply @ Reply::Json(_) => {
            let Reply::Json(v) = &reply else {
                unreachable!()
            };
            assert_eq!(v["jsonrpc"], "2.0");
            assert!(v["id"].is_string() || v["id"].is_number() || v["id"].is_null());
            assert_ne!(v.get("result").is_some(), v.get("error").is_some());
            if let Some(e) = v.get("error") {
                let code = e["code"].as_i64().expect("numeric code");
                assert!([-32700, -32600, -32601, -32602].contains(&code));
            }
            if let Some(r) = v.get("result")
                && r.get("isError").is_some()
            {
                assert!(r["isError"].is_boolean());
                assert_eq!(r["content"][0]["type"], "text");
            }
            let text = reply.body().expect("a JSON reply has a body");
            assert_eq!(&serde_json::from_str::<Value>(&text).expect("re-parses"), v);
        }
    }
});
