//! The blocking question/answer between the engine's navigation callback and
//! the parent.
//!
//! WebKitGTK asks synchronously whether a navigation may proceed, so the
//! helper sends a `nav_request` and waits here for the matching
//! `nav_decision`. The wait is bounded and the default is refusal: a parent
//! that stalls can never make the window load something unchecked.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// How long a navigation waits for the parent before it is refused.
pub const DECISION_TIMEOUT: Duration = Duration::from_secs(3);

/// Waits for the decision with `id`; answers for other ids (late replies to
/// requests already refused) are dropped. A timeout or a closed channel
/// refuses.
pub fn await_decision(decisions: &Receiver<(u64, bool)>, id: u64, timeout: Duration) -> bool {
    let give_up = Instant::now() + timeout;
    loop {
        let left = give_up.saturating_duration_since(Instant::now());
        match decisions.recv_timeout(left) {
            Ok((got, allow)) if got == id => return allow,
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return false,
        }
    }
}
