//! Contract tests for the poller trait.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use chrono::{DateTime, Utc};
use proptest::prelude::*;
use tokenmon_core::{BoxFuture, ProviderError, ProviderId, ProviderUsagePoller};

#[derive(Default)]
struct Fake {
    open: AtomicBool,
    refreshes: AtomicU32,
}

impl ProviderUsagePoller for Fake {
    fn provider(&self) -> ProviderId {
        ProviderId::Claude
    }
    fn set_menu_open(&self, open: bool) {
        self.open.store(open, Ordering::SeqCst);
    }
    fn last_refreshed_at(&self) -> Option<DateTime<Utc>> {
        None
    }
    fn last_error(&self) -> Option<ProviderError> {
        None
    }
    fn headline_used_percent(&self) -> Option<f64> {
        Some(42.0)
    }
    fn headline_resets_at(&self) -> Option<DateTime<Utc>> {
        None
    }
    fn alert_account(&self) -> Option<String> {
        None
    }
    fn start(&self) {}
    fn stop(&self) {}
    fn refresh_now(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.refreshes.fetch_add(1, Ordering::SeqCst);
        })
    }
    fn clear_snapshot(&self) {}
}

/// The poller trait is object-safe, so the app can hold a heterogeneous registry.
#[test]
fn test_poller_is_object_safe() {
    let p: Arc<dyn ProviderUsagePoller> = Arc::new(Fake::default());
    p.set_menu_open(true);
    assert_eq!(p.provider(), ProviderId::Claude);
    assert_eq!(p.headline_used_percent(), Some(42.0));
}

fn any_provider() -> impl Strategy<Value = ProviderId> {
    proptest::sample::select(ProviderId::ALL_CASES.to_vec())
}

proptest! {
    /// `normalized_order` always yields the 7 usage providers, no duplicates,
    /// no Overview, preserving the first-seen order of valid input.
    #[test]
    fn normalized_order_is_permutation(raw in proptest::collection::vec(any_provider(), 0..20)) {
        let out = ProviderId::normalized_order(&raw);
        let mut sorted = out.to_vec();
        sorted.sort();
        let mut expect = ProviderId::USAGE_PROVIDERS.to_vec();
        expect.sort();
        prop_assert_eq!(sorted, expect);
        let mut firsts: Vec<ProviderId> = vec![];
        for p in raw.iter().filter(|p| **p != ProviderId::Overview) {
            if !firsts.contains(p) { firsts.push(*p); }
        }
        prop_assert_eq!(&out[..firsts.len()], &firsts[..]);
    }
}
