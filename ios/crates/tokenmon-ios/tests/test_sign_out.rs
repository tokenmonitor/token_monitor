//! Signing a plan out.

mod common;

use common::{Phone, SECRET, figures_of, sign_in, state_of};
use tokenmon_ios::{Plan, snapshot};

/// The session leaves the Keychain and the plan's figures leave the widget,
/// while the other plan keeps its own.
#[tokio::test(flavor = "multi_thread")]
async fn sign_out_clears_the_session_and_the_widget_figures() {
    let phone = Phone::new();
    let app = phone.open();
    for plan in Plan::ALL {
        sign_in(&app.sign_in(plan), plan);
    }
    app.refresh().await;
    let dashboard = app.sign_out(Plan::Claude);
    let claude = state_of(&dashboard.plans, Plan::Claude);
    assert!(!claude.signed_in);
    assert_eq!(claude.limits, []);
    let written = snapshot::read(phone.widget_dir()).expect("a snapshot");
    assert!(!figures_of(&written, Plan::Claude).signed_in);
    assert_eq!(figures_of(&written, Plan::Claude).used_percent, None);
    assert_eq!(figures_of(&written, Plan::ChatGpt).used_percent, Some(24.0));
    app.sign_out(Plan::ChatGpt);
    app.sign_out(Plan::Grok);
    assert!(!phone.keychain.text().contains(SECRET));
    drop(app);
}
