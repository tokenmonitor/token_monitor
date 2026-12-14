//! Tool definitions and argument parsing.

use serde_json::{Value, json};
use tokenmon_core::ProviderId;
use tokenmon_mcp::tools::{
    ArgumentError, DEFAULT_HISTORY_DAYS, MAX_HISTORY_DAYS, ToolCall, ToolName, definition,
    definitions, parse_call,
};

/// Every tool name round-trips, and an unknown name is refused.
#[test]
fn tool_names_round_trip() {
    for tool in ToolName::ALL {
        assert_eq!(ToolName::parse(&tool.to_string()), Some(tool));
    }
    assert_eq!(ToolName::parse("GET_QUOTA"), None);
}

/// Every definition is named, titled, described, read-only and has an object
/// input schema that refuses extra properties.
#[test]
fn every_definition_is_complete_and_read_only() {
    let defs = definitions();
    assert_eq!(defs.len(), ToolName::ALL.len());
    for (def, tool) in defs.iter().zip(ToolName::ALL) {
        assert_eq!(def["name"], tool.as_str());
        assert!(def["title"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(def["description"].as_str().is_some_and(|s| s.len() > 20));
        assert_eq!(def["inputSchema"]["type"], "object");
        assert_eq!(def["inputSchema"]["additionalProperties"], false);
        assert_eq!(def["annotations"]["readOnlyHint"], true);
        assert_eq!(def["annotations"]["destructiveHint"], false);
    }
}

/// The provider enum in the schemas lists the eight usage providers and
/// never Overview.
#[test]
fn the_provider_schema_lists_usage_providers_only() {
    let def = definition(ToolName::GetHistory);
    let names: Vec<&str> = def["inputSchema"]["properties"]["provider"]["enum"]
        .as_array()
        .expect("enum")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let expected: Vec<&str> = ProviderId::USAGE_PROVIDERS
        .iter()
        .map(|p| p.as_str())
        .collect();
    assert_eq!(names, expected);
    assert_eq!(def["inputSchema"]["required"], json!(["provider"]));
}

/// Absent and null arguments both mean "no arguments".
#[test]
fn absent_or_null_arguments_are_empty() {
    assert_eq!(
        parse_call(ToolName::ListProviders, None),
        Ok(ToolCall::ListProviders)
    );
    assert_eq!(
        parse_call(ToolName::ListProviders, Some(&Value::Null)),
        Ok(ToolCall::ListProviders)
    );
    assert_eq!(
        parse_call(ToolName::GetQuota, None),
        Ok(ToolCall::GetQuota(None))
    );
    assert_eq!(
        parse_call(ToolName::BestProvider, None),
        Ok(ToolCall::BestProvider(0.0))
    );
}

/// Arguments that are not an object are refused.
#[test]
fn non_object_arguments_are_refused() {
    assert_eq!(
        parse_call(ToolName::GetQuota, Some(&json!(["claude"]))),
        Err(ArgumentError::NotAnObject)
    );
}

/// An argument the tool does not take is refused by name.
#[test]
fn unknown_arguments_are_refused() {
    let err = parse_call(
        ToolName::ListProviders,
        Some(&json!({ "provider": "claude" })),
    )
    .expect_err("list_providers takes nothing");
    assert_eq!(err, ArgumentError::Unknown("provider".to_owned()));
    assert!(err.to_string().contains("provider"));
}

/// A provider must be a known usage provider id; Overview, unknown ids and
/// non-strings are refused with the list of valid ids.
#[test]
fn providers_are_validated() {
    assert_eq!(
        parse_call(ToolName::GetQuota, Some(&json!({ "provider": "gemini" }))),
        Ok(ToolCall::GetQuota(Some(ProviderId::Gemini)))
    );
    for bad in [json!("overview"), json!("bard"), json!(3)] {
        let err = parse_call(ToolName::GetQuota, Some(&json!({ "provider": bad })))
            .expect_err("invalid provider");
        let text = err.to_string();
        assert!(
            text.contains("claude") && text.contains("openrouter"),
            "{text}"
        );
    }
}

/// The threshold is a number from 0 to 100.
#[test]
fn the_threshold_is_validated() {
    assert_eq!(
        parse_call(
            ToolName::BestProvider,
            Some(&json!({ "min_remaining_percent": 25 }))
        ),
        Ok(ToolCall::BestProvider(25.0))
    );
    for bad in [json!(-1), json!(100.5), json!("10")] {
        assert!(matches!(
            parse_call(
                ToolName::BestProvider,
                Some(&json!({ "min_remaining_percent": bad }))
            ),
            Err(ArgumentError::Invalid {
                name: "min_remaining_percent",
                ..
            })
        ));
    }
}

/// History needs a provider, defaults to 7 days and takes 1 to 30 whole days.
#[test]
fn history_arguments_are_validated() {
    assert_eq!(
        parse_call(ToolName::GetHistory, Some(&json!({}))),
        Err(ArgumentError::Missing("provider"))
    );
    assert_eq!(
        parse_call(ToolName::GetHistory, Some(&json!({ "provider": "claude" }))),
        Ok(ToolCall::GetHistory {
            provider: ProviderId::Claude,
            days: DEFAULT_HISTORY_DAYS
        })
    );
    assert_eq!(
        parse_call(
            ToolName::GetHistory,
            Some(&json!({ "provider": "claude", "days": 30 }))
        ),
        Ok(ToolCall::GetHistory {
            provider: ProviderId::Claude,
            days: MAX_HISTORY_DAYS
        })
    );
    for bad in [json!(0), json!(31), json!(2.5), json!(-3), json!("7")] {
        let err = parse_call(
            ToolName::GetHistory,
            Some(&json!({ "provider": "claude", "days": bad })),
        )
        .expect_err("invalid days");
        assert!(err.to_string().contains("1 to 30"), "{err}");
    }
}
