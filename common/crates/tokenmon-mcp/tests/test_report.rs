//! The report model: window construction, wire names and usability.

mod common;

use common::{fresh, now, weekly};
use serde_json::json;
use tokenmon_core::ProviderId;
use tokenmon_mcp::report::{
    AmountUnit, DataState, ProviderReport, QuotaWindow, WindowAmount, WindowKind,
};

/// Every window kind round-trips through its wire name, and unknown names are
/// refused with the name in the error.
#[test]
fn window_kind_round_trips_and_rejects_unknown_names() {
    for kind in WindowKind::ALL {
        assert_eq!(kind.to_string().parse::<WindowKind>(), Ok(kind));
        assert_eq!(json!(kind), json!(kind.as_str()));
    }
    let err = "hourly".parse::<WindowKind>().expect_err("not a kind");
    assert!(err.to_string().contains("hourly"));
}

/// A used percentage is clamped to 0..=100 and the remaining percentage is
/// its complement.
#[test]
fn window_percentages_are_clamped() {
    let low = QuotaWindow::new(WindowKind::Daily, -5.0);
    assert_eq!((low.used_percent, low.remaining_percent), (0.0, 100.0));
    assert!(!low.limit_reached);
    let mid = QuotaWindow::new(WindowKind::Daily, 25.0);
    assert_eq!((mid.used_percent, mid.remaining_percent), (25.0, 75.0));
}

/// A non-finite percentage counts as fully used, so a bad number never
/// advertises headroom.
#[test]
fn a_non_finite_percentage_counts_as_fully_used() {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let w = QuotaWindow::new(WindowKind::Monthly, bad);
        assert_eq!(w.remaining_percent, 0.0);
        assert!(w.limit_reached);
    }
}

/// A provider's limit flag marks the window as reached even below 100%, and
/// clearing it never un-reaches a full window.
#[test]
fn the_limit_flag_only_adds() {
    let flagged = QuotaWindow::new(WindowKind::FiveHour, 40.0).with_limit_reached(true);
    assert!(flagged.limit_reached);
    let full = QuotaWindow::new(WindowKind::FiveHour, 100.0).with_limit_reached(false);
    assert!(full.limit_reached);
}

/// Optional fields are left out of the wire form when absent and appear with
/// snake_case names when present.
#[test]
fn optional_fields_serialize_only_when_present() {
    let bare = json!(QuotaWindow::new(WindowKind::Weekly, 10.0));
    assert_eq!(
        bare,
        json!({ "kind": "weekly", "used_percent": 10.0, "remaining_percent": 90.0, "limit_reached": false })
    );
    let full = QuotaWindow::new(WindowKind::Credits, 50.0)
        .in_pool("Gemini Models")
        .resetting_at(Some(now()))
        .with_amount(WindowAmount {
            used: 5.0,
            limit: 10.0,
            unit: AmountUnit::Usd,
        });
    let v = json!(full);
    assert_eq!(v["pool"], "Gemini Models");
    assert_eq!(v["resets_at"], "2026-12-14T12:00:00Z");
    assert_eq!(
        v["amount"],
        json!({ "used": 5.0, "limit": 10.0, "unit": "usd" })
    );
}

/// An empty provider uses the display name, is enabled and has no data; the
/// wire form never names a credential field.
#[test]
fn an_empty_provider_has_no_data_and_no_secret_fields() {
    let p = ProviderReport::empty(ProviderId::ChatGpt);
    assert_eq!(p.name, "ChatGPT");
    assert!(p.enabled);
    assert_eq!(p.data_state, DataState::None);
    let v = json!(p);
    assert_eq!(v["provider"], "chatgpt");
    assert_eq!(v["data_state"], "none");
    let keys: Vec<&String> = v.as_object().expect("object").keys().collect();
    for forbidden in ["email", "account", "token", "cookie", "api_key", "key"] {
        assert!(
            !keys.iter().any(|k| k.contains(forbidden)),
            "{forbidden} in {keys:?}"
        );
    }
}

/// A provider is usable only when enabled, loaded and reporting a window;
/// stale data still counts.
#[test]
fn usability_needs_enabled_loaded_windows() {
    let ok = fresh(ProviderId::Claude, vec![weekly(10.0, 1)]);
    assert!(ok.is_usable());
    assert!(
        ProviderReport {
            data_state: DataState::Stale,
            ..ok.clone()
        }
        .is_usable()
    );
    assert!(
        !ProviderReport {
            enabled: false,
            ..ok.clone()
        }
        .is_usable()
    );
    assert!(
        !ProviderReport {
            data_state: DataState::None,
            ..ok.clone()
        }
        .is_usable()
    );
    assert!(
        !ProviderReport {
            windows: vec![],
            ..ok
        }
        .is_usable()
    );
}

/// The report finds a provider by id and returns `None` for one it lacks.
#[test]
fn a_report_looks_providers_up_by_id() {
    let r = common::sample();
    assert_eq!(
        r.provider(ProviderId::ChatGpt).map(|p| p.provider),
        Some(ProviderId::ChatGpt)
    );
    assert!(r.provider(ProviderId::Grok).is_none());
}
