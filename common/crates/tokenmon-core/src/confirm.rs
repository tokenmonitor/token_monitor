//! Wording of the confirmation asked before quitting or signing out, shared
//! by every client so the question reads the same everywhere.

/// "Are you sure you want to <action>?" for a verb phrase such as
/// "quit TokenMon" or "sign out of Claude".
pub fn question(action: &str) -> String {
    format!("Are you sure you want to {action}?")
}
