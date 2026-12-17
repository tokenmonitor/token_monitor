//! The poller publishes snapshots and reports what is missing.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{TimeZone, Utc};
use tokenmon_core::polling::PollOutcome;
use tokenmon_core::storage::InMemoryStringStore;
use tokenmon_core::{
    AuthSession, BoxFuture, ManualClock, ProviderError, ProviderErrorContext, ProviderId,
    ProviderUsagePoller, SessionGeneration,
};
use tokenmon_provider_gemini::{
    GeminiAccess, GeminiPollerConfig, GeminiUsagePoller, RunError, UsageSource,
};

const REAL: &str = include_str!("fixtures/usage.json");

struct Script {
    next: Mutex<Result<String, RunError>>,
    calls: AtomicUsize,
}

impl UsageSource for Script {
    fn fetch(&self) -> BoxFuture<'_, Result<String, RunError>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let r = self.next.lock().unwrap().clone();
        Box::pin(async move { r })
    }
}

struct Rig {
    poller: Arc<GeminiUsagePoller>,
    access: Arc<GeminiAccess>,
    source: Arc<Script>,
}

fn rig(enabled: bool) -> Rig {
    let source = Arc::new(Script {
        next: Mutex::new(Ok(REAL.to_owned())),
        calls: AtomicUsize::new(0),
    });
    let access = GeminiAccess::new();
    let poller = GeminiUsagePoller::new(GeminiPollerConfig {
        source: source.clone(),
        clock: Arc::new(ManualClock::new(
            Utc.with_ymd_and_hms(2026, 12, 8, 14, 0, 0).unwrap(),
        )),
        access: access.clone(),
        is_enabled: Arc::new(move || enabled),
        poll_interval: Arc::new(|_| None),
        store: Arc::new(InMemoryStringStore::default()),
    });
    Rig {
        poller,
        access,
        source,
    }
}

impl Rig {
    fn answer(&self, r: Result<String, RunError>) {
        *self.source.next.lock().unwrap() = r;
    }
}

/// A good answer publishes the snapshot, marks `agy` available and feeds the
/// headline, overview and refresh time.
#[tokio::test(flavor = "multi_thread")]
async fn test_success_publishes_and_marks_available() {
    let r = rig(true);
    assert!(r.access.state().needs_sign_in);
    assert_eq!(r.poller.perform_refresh().await, PollOutcome::Success);
    let state = r.access.state();
    assert!(state.is_signed_in && !state.needs_sign_in);
    assert_eq!(r.poller.provider(), ProviderId::Gemini);
    assert!((r.poller.headline_used_percent().unwrap() - 26.17).abs() < 0.01);
    assert!((r.poller.overview_used_percent().unwrap() - 8.25).abs() < 0.01);
    assert!(r.poller.headline_resets_at().is_some());
    assert!(r.poller.overview_resets_at().is_some());
    assert!(r.poller.last_refreshed_at().is_some());
    assert!(r.poller.last_error().is_none());
    assert!(r.poller.alert_account().is_none());
    assert_eq!(r.poller.snapshot().unwrap().groups.len(), 2);
}

/// A disabled provider never runs `agy`.
#[tokio::test(flavor = "multi_thread")]
async fn test_disabled_does_not_run_agy() {
    let r = rig(false);
    assert_eq!(r.poller.perform_refresh().await, PollOutcome::Skipped);
    assert_eq!(r.source.calls.load(Ordering::SeqCst), 0);
}

/// A missing `agy` asks for the install prompt and drops any old numbers.
#[tokio::test(flavor = "multi_thread")]
async fn test_not_installed_shows_the_prompt() {
    let r = rig(true);
    r.poller.perform_refresh().await;
    r.answer(Err(RunError::NotInstalled));
    assert_eq!(r.poller.perform_refresh().await, PollOutcome::Skipped);
    assert!(r.access.state().needs_sign_in);
    // No auth error: the panel shows the install text, not the sign-in one.
    assert_eq!(r.access.state().last_auth_error, None);
    assert!(r.poller.snapshot().is_none());
    assert_eq!(
        r.poller.last_error(),
        Some(ProviderError::NotSignedIn(ProviderErrorContext::Gemini))
    );
}

/// An `agy` that says it is signed out is reported as such.
#[tokio::test(flavor = "multi_thread")]
async fn test_signed_out_agy_is_unauthorized() {
    let r = rig(true);
    r.answer(Err(RunError::Failed("Please sign in to continue".into())));
    assert!(matches!(
        r.poller.perform_refresh().await,
        PollOutcome::Failure { .. }
    ));
    assert!(r.access.state().needs_sign_in);
    // Regression: signed out used to look exactly like not installed. agy's
    // message is kept as the auth error, which the panel reads as "installed,
    // needs a sign-in".
    assert_eq!(
        r.access.state().last_auth_error.as_deref(),
        Some("Please sign in to continue")
    );
    assert_eq!(
        r.poller.last_error(),
        Some(ProviderError::Unauthorized(ProviderErrorContext::Gemini))
    );
}

/// Any other failure keeps the last good numbers (shown as stale) and records
/// the error; the next good answer clears it.
#[tokio::test(flavor = "multi_thread")]
async fn test_transient_failures_keep_the_snapshot() {
    let r = rig(true);
    r.poller.perform_refresh().await;
    r.answer(Err(RunError::TimedOut));
    assert!(matches!(
        r.poller.perform_refresh().await,
        PollOutcome::Failure { .. }
    ));
    assert!(r.poller.snapshot().is_some());
    assert!(matches!(
        r.poller.last_error(),
        Some(ProviderError::Network(ProviderErrorContext::Gemini, _))
    ));
    r.answer(Err(RunError::Failed("boom".into())));
    r.poller.perform_refresh().await;
    assert!(matches!(
        r.poller.last_error(),
        Some(ProviderError::BadResponse(ProviderErrorContext::Gemini, _))
    ));
    r.answer(Ok("not json".into()));
    r.poller.perform_refresh().await;
    assert!(matches!(
        r.poller.last_error(),
        Some(ProviderError::BadResponse(..))
    ));
    r.answer(Ok(REAL.to_owned()));
    assert_eq!(r.poller.perform_refresh().await, PollOutcome::Success);
    assert!(r.poller.last_error().is_none());
}

/// Clearing drops the snapshot and the error.
#[tokio::test(flavor = "multi_thread")]
async fn test_clear_snapshot() {
    let r = rig(true);
    r.poller.perform_refresh().await;
    r.poller.clear_snapshot();
    assert!(r.poller.snapshot().is_none());
    assert!(r.poller.last_refreshed_at().is_none());
}

/// The access session is a no-op stand-in: no cookie, no failures, generation
/// zero is current.
#[test]
fn test_access_is_a_noop_session() {
    let a = GeminiAccess::new();
    assert!(a.cookie_header().is_none());
    assert!(!a.record_auth_failure("x"));
    a.record_auth_success();
    assert!(a.is_current(SessionGeneration::default()));
    a.set_unavailable(Some("why".into()));
    assert_eq!(a.state().last_auth_error.as_deref(), Some("why"));
    a.set_available();
    assert!(a.state().last_auth_error.is_none());
}

/// Menu-open changes wake the loop without error, and `signed_out` wording is
/// matched case-insensitively.
#[tokio::test(flavor = "multi_thread")]
async fn test_menu_open_toggle_is_harmless() {
    let r = rig(true);
    r.poller.set_menu_open(true);
    r.poller.set_menu_open(true);
    r.poller.set_menu_open(false);
    r.answer(Err(RunError::Failed("Not Authenticated".into())));
    r.poller.perform_refresh().await;
    assert_eq!(
        r.poller.last_error(),
        Some(ProviderError::Unauthorized(ProviderErrorContext::Gemini))
    );
}
