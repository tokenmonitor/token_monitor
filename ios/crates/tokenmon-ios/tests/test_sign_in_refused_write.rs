//! The Keychain refuses to store a new session.

mod common;

use std::sync::atomic::Ordering;

use common::{Phone, sign_in, state_of};
use tokenmon_ios::{Plan, SignInEffect};

/// The user stays signed out, is told so in the window, and nothing completes.
#[test]
fn a_refused_keychain_write_leaves_the_user_signed_out() {
    let phone = Phone::new();
    phone.keychain.refuse_writes.store(true, Ordering::SeqCst);
    let app = phone.open();
    let window = app.sign_in(Plan::Claude);
    let effects = sign_in(&window, Plan::Claude);
    assert!(!effects.contains(&SignInEffect::Completed));
    assert!(!window.view().done);
    assert!(!state_of(&app.dashboard().plans, Plan::Claude).signed_in);
    drop(app);
    assert!(!state_of(&phone.open().dashboard().plans, Plan::Claude).signed_in);
}
