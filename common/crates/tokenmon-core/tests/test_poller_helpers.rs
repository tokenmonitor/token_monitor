//! The refresh flag and the owner-bound polling loop builder.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use tokenmon_core::polling::{PollOutcome, PollingLoop, RefreshFlag};

/// A second claim is refused without releasing the first.
#[test]
fn test_refresh_flag_admits_one_refresh_at_a_time() {
    let flag = RefreshFlag::default();
    let first = flag.try_begin();
    assert!(first.is_some());
    assert!(flag.try_begin().is_none());
    assert!(flag.is_refreshing());
    drop(first);
    assert!(!flag.is_refreshing());
    assert!(flag.try_begin().is_some());
}

struct Owner {
    every: Option<Duration>,
    refreshes: AtomicU32,
}

/// The loop refreshes its owner without keeping it alive, and parks once the
/// owner is gone.
#[tokio::test]
async fn test_owner_bound_loop_does_not_keep_its_owner_alive() {
    let owner = Arc::new(Owner {
        every: Some(Duration::from_secs(60)),
        refreshes: AtomicU32::new(0),
    });
    let polling = PollingLoop::builder_for(
        &Arc::downgrade(&owner),
        |o: &Owner| o.every,
        |o: Arc<Owner>| async move {
            o.refreshes.fetch_add(1, Ordering::SeqCst);
            PollOutcome::Success
        },
    )
    .build();
    polling.refresh_now().await;
    assert_eq!(owner.refreshes.load(Ordering::SeqCst), 1);
    assert!(polling.delay_until_due().is_some());
    let weak = Arc::downgrade(&owner);
    drop(owner);
    assert!(weak.upgrade().is_none());
    polling.refresh_now().await;
    assert!(polling.delay_until_due().is_none());
}
