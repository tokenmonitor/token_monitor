//! Gemini's stand-in for a sign-in session: whether the Antigravity CLI is
//! installed and signed in. The panel reads it like any other session.

use std::sync::{Arc, Mutex, PoisonError};

use tokenmon_core::{AuthEventListener, AuthSession, AuthSessionState, SessionGeneration};

/// Availability of the Antigravity CLI, in the shape the panels expect of a
/// session. It holds no cookie and nothing to sign out of.
#[derive(Debug, Default)]
pub struct GeminiAccess {
    state: Mutex<AuthSessionState>,
}

impl GeminiAccess {
    /// A session that has not found `agy` yet (the prompt shows).
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// `agy` ran and returned usage.
    pub fn set_available(&self) {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.is_signed_in = true;
        s.needs_sign_in = false;
        s.last_auth_error = None;
    }

    /// `agy` is missing (`reason` is `None`) or signed out (`reason` is what
    /// `agy` said). The panel tells the two apart by whether there is a
    /// reason, and words each its own way.
    pub fn set_unavailable(&self, reason: Option<String>) {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        s.is_signed_in = false;
        s.needs_sign_in = true;
        s.last_auth_error = reason;
    }
}

impl AuthSession for GeminiAccess {
    fn cookie_header(&self) -> Option<String> {
        None
    }

    fn state(&self) -> AuthSessionState {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn record_auth_failure(&self, _reason: &str) -> bool {
        false
    }

    fn record_auth_success(&self) {}

    fn is_current(&self, generation: SessionGeneration) -> bool {
        generation == SessionGeneration::default()
    }

    fn add_listener(&self, _listener: Arc<dyn AuthEventListener>) {}
}
