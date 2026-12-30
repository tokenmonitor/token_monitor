//! What the sign-in window may load.

mod common;

use common::Phone;
use tokenmon_ios::{Plan, SignInEffect};

/// A page outside the provider's sign-in sites is refused and named to the user.
#[test]
fn a_page_outside_the_sign_in_sites_is_refused_and_named() {
    let phone = Phone::new();
    let window = phone.open().sign_in(Plan::ChatGpt);
    assert!(window.decide(&window.start_url(), true).allowed);
    let decision = window.decide("https://example.com/", true);
    assert!(!decision.allowed);
    assert!(decision.effects.iter().any(|e| matches!(
        e,
        SignInEffect::Show { view } if view.status.contains("example.com")
    )));
}

/// Plain HTTP is refused.
#[test]
fn an_insecure_page_is_refused() {
    let phone = Phone::new();
    let window = phone.open().sign_in(Plan::Claude);
    assert!(!window.decide("http://claude.ai/", true).allowed);
}
