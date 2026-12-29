//! `GeminiUsagePoller`: runs `agy usage --json` on core's polling loop and
//! publishes the snapshot.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokenmon_core::polling::{PollOutcome, PollingLoop, RefreshFlag};
use tokenmon_core::storage::TextStore;
use tokenmon_core::usage::WeekOffset;
use tokenmon_core::{Clock, ProviderError, ProviderErrorContext, ProviderId, ProviderUsagePoller};

use crate::access::GeminiAccess;
use crate::bars::{GeminiBars, GroupBars};
use crate::runner::{RunError, UsageSource};
use crate::usage::{GeminiSnapshot, parse_usage};

/// Everything a [`GeminiUsagePoller`] is wired to.
pub struct GeminiPollerConfig {
    /// Where the usage text comes from.
    pub source: Arc<dyn UsageSource>,
    /// "Now".
    pub clock: Arc<dyn Clock>,
    /// Availability of `agy`, shown by the panel; the poller keeps it current.
    pub access: Arc<GeminiAccess>,
    /// `AppSettings.isProviderEnabled(.gemini)`.
    pub is_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
    /// `AppSettings.pollInterval(for: .gemini, menuIsOpen:)`; `None` parks.
    pub poll_interval: Arc<dyn Fn(bool) -> Option<Duration> + Send + Sync>,
    /// Where each quota group's daily history is kept.
    pub store: Arc<dyn TextStore>,
}

#[derive(Default)]
struct State {
    snapshot: Option<GeminiSnapshot>,
    last_error: Option<ProviderError>,
    last_refreshed_at: Option<DateTime<Utc>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Polls the Antigravity CLI for the account's Gemini quota.
///
/// The loop's closures hold only a [`Weak`] reference, so dropping the poller
/// ends the loop.
pub struct GeminiUsagePoller {
    source: Arc<dyn UsageSource>,
    clock: Arc<dyn Clock>,
    access: Arc<GeminiAccess>,
    is_enabled: Arc<dyn Fn() -> bool + Send + Sync>,
    poll_interval: Arc<dyn Fn(bool) -> Option<Duration> + Send + Sync>,
    state: Mutex<State>,
    bars: Mutex<GeminiBars>,
    refreshing: RefreshFlag,
    menu_open: AtomicBool,
    polling: Arc<PollingLoop>,
}

impl GeminiUsagePoller {
    /// Builds (but does not start) the poller and its loop.
    ///
    /// # Panics
    /// Outside a tokio runtime (the loop spawns its waits on it).
    pub fn new(config: GeminiPollerConfig) -> Arc<Self> {
        Arc::new_cyclic(|weak: &Weak<Self>| {
            let polling = PollingLoop::builder_for(
                weak,
                Self::current_interval,
                |poller: Arc<Self>| async move { poller.perform_refresh().await },
            )
            .clock(Arc::clone(&config.clock))
            .build();
            let bars = GeminiBars::new(config.store, Arc::clone(&config.clock));
            Self {
                source: config.source,
                clock: config.clock,
                access: config.access,
                is_enabled: config.is_enabled,
                poll_interval: config.poll_interval,
                state: Mutex::new(State::default()),
                bars: Mutex::new(bars),
                refreshing: RefreshFlag::default(),
                menu_open: AtomicBool::new(false),
                polling,
            }
        })
    }

    /// The polling loop (wake, pause and resume for the app shell).
    pub fn polling_loop(&self) -> &Arc<PollingLoop> {
        &self.polling
    }

    /// The latest snapshot.
    pub fn snapshot(&self) -> Option<GeminiSnapshot> {
        lock(&self.state).snapshot.clone()
    }

    /// The bars of the quota group named `group_name`, `week_offset` windows
    /// back from its current weekly window; `None` before the first snapshot or
    /// for a group without a weekly window.
    pub fn group_bars(&self, group_name: &str, week_offset: WeekOffset) -> Option<GroupBars> {
        let snapshot = self.snapshot()?;
        let group = snapshot.groups.iter().find(|g| g.name == group_name)?;
        lock(&self.bars).bars(group, week_offset, snapshot.fetched_at)
    }

    fn current_interval(&self) -> Option<Duration> {
        (self.poll_interval)(self.menu_open.load(Ordering::SeqCst))
    }

    /// One refresh attempt. Skips when the provider is disabled or a refresh
    /// is already running.
    pub async fn perform_refresh(&self) -> PollOutcome {
        if !(self.is_enabled)() {
            return PollOutcome::Skipped;
        }
        let Some(_guard) = self.refreshing.try_begin() else {
            return PollOutcome::Skipped;
        };
        let fetched = self.source.fetch().await;
        let now = self.clock.now();
        let parsed = fetched
            .and_then(|text| parse_usage(&text, now).map_err(|e| RunError::Failed(e.to_string())));
        if let Ok(snapshot) = &parsed {
            lock(&self.bars).record(snapshot);
        }
        let mut s = lock(&self.state);
        s.last_refreshed_at = Some(now);
        match parsed {
            Ok(snapshot) => {
                self.access.set_available();
                s.snapshot = Some(snapshot);
                s.last_error = None;
                PollOutcome::Success
            }
            Err(RunError::NotInstalled) => {
                self.access.set_unavailable(None);
                s.snapshot = None;
                s.last_error = Some(ProviderError::NotSignedIn(ProviderErrorContext::Gemini));
                PollOutcome::Skipped
            }
            Err(RunError::TimedOut) => {
                s.last_error = Some(ProviderError::Network(
                    ProviderErrorContext::Gemini,
                    "agy did not answer in time".to_owned(),
                ));
                PollOutcome::Failure { retry_after: None }
            }
            Err(RunError::Failed(message)) => {
                if signed_out(&message) {
                    // An auth error (unlike the missing-CLI case) tells the
                    // panel agy is installed and only needs a sign-in.
                    self.access.set_unavailable(Some(message));
                    s.snapshot = None;
                    s.last_error = Some(ProviderError::Unauthorized(ProviderErrorContext::Gemini));
                } else {
                    s.last_error = Some(ProviderError::BadResponse(
                        ProviderErrorContext::Gemini,
                        message,
                    ));
                }
                PollOutcome::Failure { retry_after: None }
            }
        }
    }
}

/// True when `agy`'s message says the CLI has no login.
fn signed_out(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    [
        "sign in",
        "sign-in",
        "log in",
        "login",
        "not authenticated",
        "unauthenticated",
        "authenticate",
    ]
    .iter()
    .any(|needle| m.contains(needle))
}

impl ProviderUsagePoller for GeminiUsagePoller {
    fn provider(&self) -> ProviderId {
        ProviderId::Gemini
    }

    fn set_menu_open(&self, open: bool) {
        if self.menu_open.swap(open, Ordering::SeqCst) != open {
            self.polling.wake();
        }
    }

    fn last_refreshed_at(&self) -> Option<DateTime<Utc>> {
        lock(&self.state).last_refreshed_at
    }

    fn last_error(&self) -> Option<ProviderError> {
        lock(&self.state).last_error.clone()
    }

    fn headline_used_percent(&self) -> Option<f64> {
        lock(&self.state)
            .snapshot
            .as_ref()
            .and_then(GeminiSnapshot::headline_used_percent)
    }

    fn headline_resets_at(&self) -> Option<DateTime<Utc>> {
        lock(&self.state)
            .snapshot
            .as_ref()
            .and_then(GeminiSnapshot::headline_resets_at)
    }

    fn overview_used_percent(&self) -> Option<f64> {
        lock(&self.state)
            .snapshot
            .as_ref()
            .and_then(GeminiSnapshot::overview_used_percent)
    }

    fn overview_resets_at(&self) -> Option<DateTime<Utc>> {
        lock(&self.state)
            .snapshot
            .as_ref()
            .and_then(GeminiSnapshot::overview_resets_at)
    }

    fn alert_account(&self) -> Option<String> {
        None
    }

    tokenmon_core::delegate_polling_lifecycle!(polling);

    fn clear_snapshot(&self) {
        *lock(&self.state) = State::default();
    }
}
