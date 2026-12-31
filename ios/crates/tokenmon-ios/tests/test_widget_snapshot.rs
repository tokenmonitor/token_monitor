//! The file the widget reads.

mod common;

use common::{Phone, SECRET, sign_in};
use tokenmon_ios::snapshot::{self, FILE_NAME};
use tokenmon_ios::{Limit, Plan, PlanState};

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

/// The widget decodes these names in Swift (`SharedSnapshot.swift`), so they
/// are a contract.
#[test]
fn the_snapshot_keeps_the_names_the_widget_reads() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let states = Plan::ALL.map(|plan| PlanState {
        plan,
        on: true,
        signed_in: true,
        email: Some("person@example.com".to_owned()),
        plan_name: None,
        limits: vec![Limit {
            label: "Weekly".to_owned(),
            used_percent: 62.0,
            resets_at: Some(2),
            caption: None,
            weekly: true,
            short: false,
        }],
        pool_title: None,
        breakdown: None,
        resets: None,
        updated_at: Some(1),
        error: None,
    });
    snapshot::write(folder.path(), &states).expect("writable");
    let text = std::fs::read_to_string(folder.path().join(FILE_NAME)).expect("readable");
    let entry = |plan: &str| {
        format!(
            r#"{{"plan":"{plan}","signed_in":true,"off":false,"label":"Weekly","used_percent":62.0,"resets_at":2,"updated_at":1}}"#
        )
    };
    assert_eq!(
        text,
        format!(
            r#"{{"plans":[{},{},{}]}}"#,
            entry("claude"),
            entry("chatgpt"),
            entry("grok")
        )
    );
}
