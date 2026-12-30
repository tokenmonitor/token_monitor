//! The file the widget reads.

mod common;

use common::{Phone, SECRET, sign_in};
use tokenmon_ios::Plan;
use tokenmon_ios::snapshot::{self, FILE_NAME};

/// A refresh writes each plan's weekly figures and no credential.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_writes_figures_and_no_credential() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    assert_eq!(app.refresh().await.widget_error, None);
    let written = snapshot::read(phone.widget_dir()).expect("a snapshot");
    let claude = &written.plans[0];
    assert_eq!(claude.plan, "claude");
    assert_eq!(claude.label.as_deref(), Some("Weekly"));
    assert_eq!(claude.used_percent, Some(62.0));
    assert!(!written.plans[1].signed_in);
    let text = std::fs::read_to_string(phone.widget_dir().join(FILE_NAME)).expect("readable");
    assert!(!text.contains(SECRET));
    assert!(!text.contains("fixture-org"));
    drop(app);
}

/// Opening the app again leaves the last figures for the widget until a refresh
/// replaces them.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_does_not_blank_the_widget() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    let before = snapshot::read(phone.widget_dir());
    drop(app);
    let app = phone.open();
    app.dashboard();
    assert_eq!(snapshot::read(phone.widget_dir()), before);
    drop(app);
}
