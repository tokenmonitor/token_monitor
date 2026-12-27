//! Threshold alerts: feeds every poller's headline into the core
//! [`ThresholdNotifier`] (spec 01 section 5, "Wiring").
//!
//! The Mac observes `headlineUsedPercent`; there is no observation framework
//! here, so [`AlertWatcher::spawn`] re-evaluates on a short tick. That is safe
//! because [`ThresholdNotifier::evaluate`] is idempotent: it records the last
//! notified threshold, so repeated evaluation of the same value stays quiet.
//!
//! The same tick records whether the account shares one Grok pool, which
//! decides what the alert, the tabs and the menu bar show.

use std::sync::Arc;
use std::time::Duration;

use tokenmon_core::ProviderId;
use tokenmon_core::alerts::ThresholdNotifier;
use tokenmon_core::settings::{AppSettings, Settings};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use crate::registry::ProviderRegistry;

/// How often headlines are re-evaluated.
pub const EVALUATION_TICK: Duration = Duration::from_secs(2);

/// Evaluates usage alerts for every registered provider.
#[derive(Clone)]
pub struct AlertWatcher {
    registry: ProviderRegistry,
    settings: Arc<AppSettings>,
    notifier: ThresholdNotifier,
}

impl AlertWatcher {
    /// A watcher over `registry`.
    pub fn new(
        registry: ProviderRegistry,
        settings: Arc<AppSettings>,
        notifier: ThresholdNotifier,
    ) -> Self {
        Self {
            registry,
            settings,
            notifier,
        }
    }

    /// Records the latest shared pool reading, then evaluates every provider
    /// that has a headline percentage, and the pool as a whole when shared.
    pub fn evaluate_all(&self) {
        if let Some(shared) = self.registry.shared_pool() {
            self.settings.set_shared_pool(shared);
        }
        let settings = self.settings.snapshot();
        for e in self.registry.entries() {
            let Some(used) = e.poller.headline_used_percent() else {
                continue;
            };
            self.notifier.evaluate(
                e.provider,
                used,
                &settings,
                e.poller.alert_account().as_deref(),
                e.poller.headline_resets_at(),
            );
        }
        self.evaluate_pool(&settings);
    }

    /// The alert of a shared pool, read from the source of its figures.
    fn evaluate_pool(&self, settings: &Settings) {
        let source = settings.headline_source(ProviderId::GrokAll);
        let Some(e) = self.registry.entry(source) else {
            return;
        };
        let Some(used) = e.poller.headline_used_percent() else {
            return;
        };
        self.notifier.evaluate(
            ProviderId::GrokAll,
            used,
            settings,
            e.poller.alert_account().as_deref(),
            e.poller.headline_resets_at(),
        );
    }

    /// Evaluates every [`EVALUATION_TICK`] on `handle` until aborted.
    pub fn spawn(self, handle: &Handle) -> JoinHandle<()> {
        handle.spawn(async move {
            let mut tick = tokio::time::interval(EVALUATION_TICK);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                self.evaluate_all();
            }
        })
    }
}
