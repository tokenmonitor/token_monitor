//! The one-refresh-at-a-time flag of a poller.

use std::sync::atomic::{AtomicBool, Ordering};

/// Whether a poller's refresh is running.
///
/// # Examples
///
/// ```
/// use tokenmon_core::polling::RefreshFlag;
///
/// let flag = RefreshFlag::default();
/// let running = flag.try_begin().expect("idle");
/// assert!(flag.try_begin().is_none());
/// drop(running);
/// assert!(!flag.is_refreshing());
/// ```
#[derive(Debug, Default)]
pub struct RefreshFlag(AtomicBool);

/// Marks a refresh as running until dropped.
#[derive(Debug)]
pub struct RefreshGuard<'a>(&'a AtomicBool);

impl RefreshFlag {
    /// Claims the flag, or `None` while another refresh holds it.
    #[must_use]
    pub fn try_begin(&self) -> Option<RefreshGuard<'_>> {
        // Lazy: a guard built for a claim that failed would clear the flag.
        (!self.0.swap(true, Ordering::SeqCst)).then(|| RefreshGuard(&self.0))
    }

    /// Whether a refresh is running.
    #[must_use]
    pub fn is_refreshing(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl Drop for RefreshGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
