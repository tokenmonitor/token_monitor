//! A finished sign-in window stores the session.

mod common;

use common::{Phone, SECRET, sign_in, state_of};
use tokenmon_ios::{Plan, SignInEffect};

/// Returning from the identity provider stores the cookies in the Keychain and
/// reports the sign-in as complete, for each plan.
#[test]
fn a_returning_sign_in_is_stored_in_the_keychain() {
    for plan in Plan::ALL {
        let phone = Phone::new();
        let app = phone.open();
        let effects = sign_in(&app.sign_in(plan), plan);
        assert!(effects.contains(&SignInEffect::Completed), "{plan:?}");
        assert!(state_of(&app.dashboard().plans, plan).signed_in);
        assert!(phone.keychain.text().contains(SECRET));
    }
}

/// A session stored by one run of the app is there for the next.
#[test]
fn a_stored_session_survives_a_restart() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    drop(app);
    let dashboard = phone.open().dashboard();
    assert!(state_of(&dashboard.plans, Plan::Claude).signed_in);
    assert!(!state_of(&dashboard.plans, Plan::ChatGpt).signed_in);
}
