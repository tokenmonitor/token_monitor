//! Navigation snapshots, sent only when they change.

use tokenmon_signin_protocol::HelperMsg;

/// Remembers the last snapshot sent.
#[derive(Debug, Default)]
pub struct SnapshotTracker {
    last: Option<HelperMsg>,
}

impl SnapshotTracker {
    /// The message to send for this state, or `None` when it equals the last
    /// one sent.
    pub fn update(
        &mut self,
        can_go_back: bool,
        can_go_forward: bool,
        loading: bool,
        url: Option<String>,
    ) -> Option<HelperMsg> {
        let msg = HelperMsg::Snapshot {
            can_go_back,
            can_go_forward,
            loading,
            url,
        };
        if self.last.as_ref() == Some(&msg) {
            return None;
        }
        self.last = Some(msg.clone());
        Some(msg)
    }

    /// Forgets the last snapshot (the active view changed), so the next
    /// [`update`](Self::update) always sends.
    pub fn reset(&mut self) {
        self.last = None;
    }
}
