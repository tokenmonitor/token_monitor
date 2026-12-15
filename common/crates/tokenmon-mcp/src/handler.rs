//! The JSON-RPC 2.0 / MCP request handler, independent of any transport.
//!
//! [`McpHandler::handle`] takes one request body and returns what to send
//! back. It is stateless: every request is answered from the
//! [`ReportSource`] as it is now, so `initialize` is answered but not
//! required before `tools/call`. Batches (a JSON array) are refused, as in
//! MCP 2025-06-18 and later.
//!
//! Protocol errors (bad JSON, unknown method, unknown tool) are JSON-RPC
//! errors; a tool call with bad arguments or for missing data is a tool
//! result with `isError: true`, so the agent can read the message and
//! correct itself.

use serde_json::{Value, json};
use tokenmon_core::ProviderId;

use crate::ranking::rank;
use crate::report::{ProviderHistory, ProviderReport, ProviderSummary, QuotaReport};
use crate::tools::{ToolCall, ToolName, definitions, parse_call};

/// MCP protocol versions this server speaks, newest first.
pub const SUPPORTED_PROTOCOL_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

/// The server name in `initialize`.
pub const SERVER_NAME: &str = "tokenmon";

/// What the app gives the handler: the live report and recorded history.
pub trait ReportSource: Send + Sync {
    /// Every provider's report as of now.
    fn quota(&self) -> QuotaReport;

    /// The last `days` days of `provider`'s history, or `None` when TokenMon
    /// records none for it.
    fn history(&self, provider: ProviderId, days: u32) -> Option<ProviderHistory>;
}

/// JSON-RPC error codes the handler uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// The body is not JSON.
    ParseError,
    /// The body is JSON but not a single JSON-RPC request.
    InvalidRequest,
    /// No such method.
    MethodNotFound,
    /// The method's params are wrong (including an unknown tool name).
    InvalidParams,
}

impl ErrorCode {
    /// The numeric code.
    pub const fn code(self) -> i64 {
        match self {
            Self::ParseError => -32700,
            Self::InvalidRequest => -32600,
            Self::MethodNotFound => -32601,
            Self::InvalidParams => -32602,
        }
    }
}

/// What to send back for one body.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// A notification or a client response: nothing to send (HTTP 202).
    Accepted,
    /// A JSON-RPC response object.
    Json(Value),
}

impl Reply {
    /// The response as JSON text, `None` for [`Reply::Accepted`].
    pub fn body(&self) -> Option<String> {
        match self {
            Self::Accepted => None,
            Self::Json(v) => Some(v.to_string()),
        }
    }
}

/// Answers MCP requests from a [`ReportSource`].
pub struct McpHandler<S> {
    source: S,
    version: String,
}

fn error(id: &Value, code: ErrorCode, message: &str) -> Reply {
    Reply::Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code.code(), "message": message }
    }))
}

fn success(id: &Value, result: Value) -> Reply {
    let mut v = json!({ "jsonrpc": "2.0", "id": id });
    v["result"] = result;
    Reply::Json(v)
}

/// A tool result: the structured value, also as text for clients that only
/// read `content`.
fn tool_result(structured: Value) -> Value {
    let mut v = json!({
        "content": [{ "type": "text", "text": structured.to_string() }],
        "isError": false
    });
    v["structuredContent"] = structured;
    v
}

fn tool_error(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

/// The id of a request: a string or a number. `null`, absent and anything
/// else are not valid MCP request ids.
fn valid_id(id: Option<&Value>) -> Option<&Value> {
    id.filter(|v| v.is_string() || v.is_number())
}

/// Distinguish absent measurements from blocked windows and unsupported cadences.
/// A multi-pool provider is exhausted only when every matching pool is blocked.
fn window_status(p: &ProviderReport, kind: crate::report::WindowKind) -> &'static str {
    use crate::report::WindowKind;
    if !p.enabled {
        return "disabled";
    }
    let mut matches = p.windows.iter().filter(|w| w.kind == kind).peekable();
    if matches.peek().is_some() {
        return if matches.all(|w| w.limit_reached) {
            "exhausted"
        } else {
            "available"
        };
    }
    match p.provider {
        ProviderId::Cursor | ProviderId::OpenRouter | ProviderId::Overview => "unsupported",
        ProviderId::Grok | ProviderId::Grokbot if kind == WindowKind::FiveHour => "unsupported",
        _ => "missing",
    }
}

fn provider_value(p: &ProviderReport, summary: bool) -> Value {
    use crate::report::WindowKind;
    let mut v = if summary {
        json!(ProviderSummary::from(p))
    } else {
        json!(p)
    };
    v["window_status"] = json!({"five_hour":window_status(p,WindowKind::FiveHour),"weekly":window_status(p,WindowKind::Weekly)});
    v
}

impl<S: ReportSource> McpHandler<S> {
    /// A handler that reports `server_version` (the app version) in
    /// `initialize`.
    pub fn new(source: S, server_version: impl Into<String>) -> Self {
        Self {
            source,
            version: server_version.into(),
        }
    }

    /// The report source.
    pub fn source(&self) -> &S {
        &self.source
    }

    /// Handles one request body.
    ///
    /// # Examples
    ///
    /// ```
    /// use chrono::Utc;
    /// use serde_json::json;
    /// use tokenmon_core::ProviderId;
    /// use tokenmon_mcp::handler::{McpHandler, Reply, ReportSource};
    /// use tokenmon_mcp::report::{ProviderHistory, QuotaReport};
    ///
    /// struct Empty;
    /// impl ReportSource for Empty {
    ///     fn quota(&self) -> QuotaReport {
    ///         QuotaReport { generated_at: Utc::now(), providers: vec![] }
    ///     }
    ///     fn history(&self, _: ProviderId, _: u32) -> Option<ProviderHistory> {
    ///         None
    ///     }
    /// }
    ///
    /// let h = McpHandler::new(Empty, "1.0.0");
    /// let Reply::Json(r) = h.handle(br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#) else {
    ///     panic!("ping is a request");
    /// };
    /// assert_eq!(r["result"], json!({}));
    /// assert_eq!(h.handle(br#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#), Reply::Accepted);
    /// ```
    pub fn handle(&self, body: &[u8]) -> Reply {
        let Ok(value) = serde_json::from_slice::<Value>(body) else {
            return error(&Value::Null, ErrorCode::ParseError, "parse error");
        };
        let Value::Object(msg) = value else {
            return error(
                &Value::Null,
                ErrorCode::InvalidRequest,
                "expected one JSON-RPC request object; batches are not supported",
            );
        };
        let id = msg.get("id");
        if msg.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            let id = valid_id(id).cloned().unwrap_or(Value::Null);
            return error(&id, ErrorCode::InvalidRequest, "jsonrpc must be \"2.0\"");
        }
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            // A response to a server request; this server sends none.
            return if msg.contains_key("result") || msg.contains_key("error") {
                Reply::Accepted
            } else {
                error(&Value::Null, ErrorCode::InvalidRequest, "missing method")
            };
        };
        if id.is_none() {
            return Reply::Accepted;
        }
        let Some(id) = valid_id(id) else {
            return error(
                &Value::Null,
                ErrorCode::InvalidRequest,
                "id must be a string or a number",
            );
        };
        self.request(id, method, msg.get("params"))
    }

    fn request(&self, id: &Value, method: &str, params: Option<&Value>) -> Reply {
        match method {
            "initialize" => success(id, self.initialize(params)),
            "ping" => success(id, json!({})),
            "tools/list" => success(id, json!({ "tools": definitions() })),
            "tools/call" => self.call(id, params),
            _ => error(id, ErrorCode::MethodNotFound, "method not found"),
        }
    }

    fn initialize(&self, params: Option<&Value>) -> Value {
        let asked = params
            .and_then(|p| p.get("protocolVersion"))
            .and_then(Value::as_str);
        let version = SUPPORTED_PROTOCOL_VERSIONS
            .into_iter()
            .find(|v| Some(*v) == asked)
            .unwrap_or(SUPPORTED_PROTOCOL_VERSIONS[0]);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": SERVER_NAME, "title": "TokenMon", "version": self.version },
            "instructions": "Read-only view of the AI usage quotas TokenMon monitors. \
                Call best_provider to pick where to send work, get_quota for the windows \
                behind it, get_history for recent daily and per-model usage."
        })
    }

    fn call(&self, id: &Value, params: Option<&Value>) -> Reply {
        let Some(name) = params.and_then(|p| p.get("name")).and_then(Value::as_str) else {
            return error(id, ErrorCode::InvalidParams, "params.name must be a string");
        };
        let Some(tool) = ToolName::parse(name) else {
            return error(id, ErrorCode::InvalidParams, "unknown tool");
        };
        let result = match parse_call(tool, params.and_then(|p| p.get("arguments"))) {
            Ok(call) => self.run(&call),
            Err(e) => tool_error(&e.to_string()),
        };
        success(id, result)
    }

    fn run(&self, call: &ToolCall) -> Value {
        match call {
            ToolCall::ListProviders => {
                let report = self.source.quota();
                let providers: Vec<_> = report
                    .providers
                    .iter()
                    .map(|p| provider_value(p, true))
                    .collect();
                tool_result(json!({ "generated_at": report.generated_at, "providers": providers }))
            }
            ToolCall::GetQuota(provider) => {
                let report = self.source.quota();
                let providers: Vec<_> = report
                    .providers
                    .iter()
                    .filter(|p| provider.is_none_or(|want| p.provider == want))
                    .map(|p| provider_value(p, false))
                    .collect();
                if let (Some(want), true) = (provider, providers.is_empty()) {
                    return tool_error(&format!("TokenMon does not monitor {want}"));
                }
                tool_result(json!({ "generated_at": report.generated_at, "providers": providers }))
            }
            ToolCall::BestProvider(min) => {
                let report = self.source.quota();
                tool_result(json!({
                    "generated_at": report.generated_at,
                    "min_remaining_percent": min,
                    "ranking": rank(&report, *min)
                }))
            }
            ToolCall::GetHistory { provider, days } => {
                match self.source.history(*provider, *days) {
                    Some(h) => tool_result(json!(h)),
                    None => tool_error(&format!("TokenMon records no history for {provider}")),
                }
            }
        }
    }
}
