//! Wording of the confirmation asked before quitting or signing out, shared
//! by every client so the question reads the same everywhere. Each question
//! is one whole sentence so every language can phrase it naturally.

use crate::tr;

/// "Are you sure you want to quit TokenMon?"
pub fn quit_question() -> String {
    tr!("Are you sure you want to quit TokenMon?")
}

/// "Are you sure you want to sign out of <provider>?"
pub fn sign_out_question(provider: &str) -> String {
    tr!("Are you sure you want to sign out of {}?", provider)
}

/// The Yes button.
pub fn yes() -> String {
    tr!("Yes")
}

/// The Cancel button.
pub fn cancel() -> String {
    tr!("Cancel")
}
