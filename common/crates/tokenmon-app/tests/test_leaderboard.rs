//! Public reporting must keep unknown labels and pre-consent history local.
use chrono::NaiveDate;
use std::sync::Arc;
use tokenmon_app::leaderboard::{Board, reports};
use tokenmon_core::{ProviderId, storage::tokens::TokenRow};
use tokenmon_platform::secrets::{FakeEncryptor, Vault};

/// Key backup never overwrites a file or transfers consent.
#[test]
fn identity_lifecycle() {
    let dir = tempfile::tempdir().expect("temp");
    let enc = Arc::new(FakeEncryptor::default());
    let vault = Arc::new(Vault::new(dir.path(), enc.clone()));
    let settings = Arc::new(tokenmon_core::settings::SettingsFile::in_memory());
    let board = Board::open(vault.clone(), settings.clone());
    assert_eq!(board.status(), (false, String::new()));
    enc.set_fail_protect(true);
    assert!(!board.enable(true));
    assert!(!board.status().0);
    enc.set_fail_protect(false);
    assert!(board.enable(true));
    let id = board.status().1;
    assert_eq!(id.len(), 64);
    assert_eq!(
        Board::open(vault.clone(), settings.clone()).status(),
        (true, id.clone())
    );
    let path = dir.path().join("backup");
    assert!(board.export(&path));
    assert!(!board.export(&path));
    assert!(board.rotate());
    assert_ne!(board.status().1, id);
    assert!(board.enable(false));
    assert!(board.import(&path));
    assert_eq!(
        Board::open(vault.clone(), settings.clone()).status(),
        (false, id.clone())
    );
    std::fs::write(&path, "bad").expect("fixture");
    assert!(!board.import(&path));
    assert_eq!(board.status(), (false, id));
    assert!(board.enable(true));
    enc.set_fail_protect(true);
    assert!(!board.enable(false));
    assert!(!board.status().0);
    assert!(!Board::open(vault, settings).status().0);
}

/// Send complete days within the consent window and aggregate private model aliases.
#[test]
fn disclosure_bounds() {
    let day = NaiveDate::from_ymd_opt(2026, 12, 12).expect("date");
    let row = |day, model: &str| TokenRow {
        day,
        model: model.into(),
        provider: ProviderId::Claude,
        tokens: 10,
    };
    let today = day.succ_opt().expect("today");
    let rows = [
        row(day, "company-private"),
        row(day, "/home/name/project"),
        row(day, "anthropic/claude-opus-4-6"),
        row(today, "today"),
        row(day.pred_opt().expect("earlier"), "before"),
    ];
    let batches = reports(&rows, day, today);
    assert_eq!(batches.len(), 1);
    assert_eq!(
        batches[0].1,
        vec![
            serde_json::json!({"provider":"claude","model":"claude-opus-4-6","tokens":10}),
            serde_json::json!({"provider":"claude","model":"other","tokens":20})
        ]
    );
    assert_eq!(reports(&rows, day, today + chrono::Days::new(29)), vec![]);
}
