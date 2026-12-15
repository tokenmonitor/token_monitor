//! The four MCP tools: their definitions (`tools/list`) and their arguments,
//! parsed into typed calls before anything runs.

use std::fmt;

use serde_json::{Map, Value, json};
use thiserror::Error;
use tokenmon_core::ProviderId;

/// Days `get_history` returns when the caller does not say.
pub const DEFAULT_HISTORY_DAYS: u32 = 7;

/// Most days `get_history` returns (TokenMon keeps 30 days).
pub const MAX_HISTORY_DAYS: u32 = 30;

/// A tool name.
///
/// # Examples
///
/// ```
/// use tokenmon_mcp::tools::ToolName;
///
/// assert_eq!(ToolName::parse("get_quota"), Some(ToolName::GetQuota));
/// assert_eq!(ToolName::GetQuota.to_string(), "get_quota");
/// assert_eq!(ToolName::parse("rm_rf"), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolName {
    /// `list_providers`.
    ListProviders,
    /// `get_quota`.
    GetQuota,
    /// `best_provider`.
    BestProvider,
    /// `get_history`.
    GetHistory,
}

impl ToolName {
    /// Every tool, in `tools/list` order.
    pub const ALL: [Self; 4] = [
        Self::ListProviders,
        Self::GetQuota,
        Self::BestProvider,
        Self::GetHistory,
    ];

    /// The wire name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ListProviders => "list_providers",
            Self::GetQuota => "get_quota",
            Self::BestProvider => "best_provider",
            Self::GetHistory => "get_history",
        }
    }

    /// The tool named `name`, if any.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.as_str() == name)
    }
}

impl fmt::Display for ToolName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A validated tool call.
#[derive(Debug, Clone, PartialEq)]
pub enum ToolCall {
    /// Every provider's state, without windows.
    ListProviders,
    /// Quota windows of one provider, or of all when `None`.
    GetQuota(Option<ProviderId>),
    /// Pools ranked by headroom, keeping those with at least this many
    /// percent left.
    BestProvider(f64),
    /// The last `days` days of one provider's history.
    GetHistory {
        /// Which provider.
        provider: ProviderId,
        /// How many days, `1..=MAX_HISTORY_DAYS`.
        days: u32,
    },
}

/// Why arguments were refused. Shown to the agent as a tool error so it can
/// correct the call.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ArgumentError {
    /// `arguments` was present but not a JSON object.
    #[error("arguments must be a JSON object")]
    NotAnObject,
    /// An argument the tool does not take.
    #[error("unknown argument {0:?}")]
    Unknown(String),
    /// A required argument is absent.
    #[error("missing required argument {0:?}")]
    Missing(&'static str),
    /// An argument has the wrong type or is out of range.
    #[error("argument {name:?} {reason}")]
    Invalid {
        /// The argument.
        name: &'static str,
        /// What is wrong, phrased to follow the name.
        reason: String,
    },
}

fn provider_names() -> String {
    ProviderId::USAGE_PROVIDERS
        .iter()
        .map(|p| p.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

fn provider_schema() -> Value {
    let names: Vec<&str> = ProviderId::USAGE_PROVIDERS
        .iter()
        .map(|p| p.as_str())
        .collect();
    json!({ "type": "string", "enum": names, "description": "Provider id." })
}

/// Every tool only reads TokenMon's own state.
fn read_only() -> Value {
    json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false
    })
}

/// The `tools/list` entry of `tool`.
pub fn definition(tool: ToolName) -> Value {
    let (title, description, schema) = match tool {
        ToolName::ListProviders => (
            "List providers",
            "Every AI provider TokenMon monitors: whether it is enabled, signed in, and whether its usage data is fresh, stale or not loaded.",
            json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        ),
        ToolName::GetQuota => (
            "Get quota",
            "Quota windows (five_hour, daily, weekly, monthly, credits) with used and remaining percent, reset time, limit-reached flag and plan. ChatGPT includes Codex (provider chatgpt). Check data_state, last_refreshed_at and window_status before routing. Omit provider for all providers.",
            json!({
                "type": "object",
                "properties": { "provider": provider_schema() },
                "additionalProperties": false
            }),
        ),
        ToolName::BestProvider => (
            "Best provider",
            "Load-balancing hint: usable provider pools ranked by the headroom of the window that runs out first, then by soonest reset. Pools at their limit are left out.",
            json!({
                "type": "object",
                "properties": {
                    "min_remaining_percent": {
                        "type": "number", "minimum": 0, "maximum": 100, "default": 0,
                        "description": "Leave out pools with less headroom than this."
                    }
                },
                "additionalProperties": false
            }),
        ),
        ToolName::GetHistory => (
            "Get history",
            "Daily usage (percent of the main window, tokens, cost) and per-model usage TokenMon recorded for one provider.",
            json!({
                "type": "object",
                "properties": {
                    "provider": provider_schema(),
                    "days": {
                        "type": "integer", "minimum": 1, "maximum": MAX_HISTORY_DAYS,
                        "default": DEFAULT_HISTORY_DAYS,
                        "description": "Number of most recent days."
                    }
                },
                "required": ["provider"],
                "additionalProperties": false
            }),
        ),
    };
    json!({
        "name": tool.as_str(),
        "title": title,
        "description": description,
        "inputSchema": schema,
        "annotations": read_only()
    })
}

/// Every tool's definition, in `tools/list` order.
pub fn definitions() -> Vec<Value> {
    ToolName::ALL.into_iter().map(definition).collect()
}

/// The arguments object: absent and `null` mean no arguments.
fn object(arguments: Option<&Value>) -> Result<Map<String, Value>, ArgumentError> {
    match arguments {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(map)) => Ok(map.clone()),
        Some(_) => Err(ArgumentError::NotAnObject),
    }
}

fn only(args: &Map<String, Value>, allowed: &[&str]) -> Result<(), ArgumentError> {
    match args.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(ArgumentError::Unknown(k.clone())),
        None => Ok(()),
    }
}

fn provider(args: &Map<String, Value>) -> Result<Option<ProviderId>, ArgumentError> {
    let Some(v) = args.get("provider") else {
        return Ok(None);
    };
    let invalid = || ArgumentError::Invalid {
        name: "provider",
        reason: format!("must be one of: {}", provider_names()),
    };
    if v.as_str() == Some("codex") {
        return Ok(Some(ProviderId::ChatGpt));
    }
    let id: ProviderId = v
        .as_str()
        .ok_or_else(invalid)?
        .parse()
        .map_err(|_| invalid())?;
    if id == ProviderId::Overview {
        return Err(invalid());
    }
    Ok(Some(id))
}

fn min_remaining(args: &Map<String, Value>) -> Result<f64, ArgumentError> {
    let Some(v) = args.get("min_remaining_percent") else {
        return Ok(0.0);
    };
    v.as_f64()
        .filter(|n| (0.0..=100.0).contains(n))
        .ok_or_else(|| ArgumentError::Invalid {
            name: "min_remaining_percent",
            reason: "must be a number from 0 to 100".to_owned(),
        })
}

fn days(args: &Map<String, Value>) -> Result<u32, ArgumentError> {
    let Some(v) = args.get("days") else {
        return Ok(DEFAULT_HISTORY_DAYS);
    };
    v.as_u64()
        .filter(|n| (1..=u64::from(MAX_HISTORY_DAYS)).contains(n))
        .map(|n| n as u32)
        .ok_or_else(|| ArgumentError::Invalid {
            name: "days",
            reason: format!("must be an integer from 1 to {MAX_HISTORY_DAYS}"),
        })
}

/// Validates `arguments` for `tool`.
///
/// # Examples
///
/// ```
/// use serde_json::json;
/// use tokenmon_core::ProviderId;
/// use tokenmon_mcp::tools::{ToolCall, ToolName, parse_call};
///
/// let call = parse_call(ToolName::GetHistory, Some(&json!({ "provider": "claude" })));
/// assert_eq!(call, Ok(ToolCall::GetHistory { provider: ProviderId::Claude, days: 7 }));
/// assert!(parse_call(ToolName::GetHistory, None).is_err());
/// ```
pub fn parse_call(tool: ToolName, arguments: Option<&Value>) -> Result<ToolCall, ArgumentError> {
    let args = object(arguments)?;
    match tool {
        ToolName::ListProviders => only(&args, &[]).map(|()| ToolCall::ListProviders),
        ToolName::GetQuota => {
            only(&args, &["provider"])?;
            Ok(ToolCall::GetQuota(provider(&args)?))
        }
        ToolName::BestProvider => {
            only(&args, &["min_remaining_percent"])?;
            Ok(ToolCall::BestProvider(min_remaining(&args)?))
        }
        ToolName::GetHistory => {
            only(&args, &["provider", "days"])?;
            Ok(ToolCall::GetHistory {
                provider: provider(&args)?.ok_or(ArgumentError::Missing("provider"))?,
                days: days(&args)?,
            })
        }
    }
}
