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

/// Missing keys and invalid backups fail closed. An idempotent switch never rotates the identity.
#[test]
fn incomplete_key_material_is_rejected() {
    let dir = tempfile::tempdir().expect("temp");
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    let file = Arc::new(tokenmon_core::settings::SettingsFile::in_memory());
    let b = Board::open(vault, file);
    let path = dir.path().join("missing");
    assert!(b.enable(false));
    assert!(!b.export(&path));
    assert!(!b.import(&path));
    std::fs::write(&path, "a".repeat(500)).expect("long file");
    assert!(!b.import(&path));
    assert!(b.enable(true));
    let status = b.status();
    assert!(b.enable(true));
    assert_eq!(b.status(), status);
    let day = NaiveDate::from_ymd_opt(2026, 12, 1).expect("day");
    let rows = [
        (ProviderId::Claude, 0),
        (ProviderId::Cursor, u64::MAX),
        (ProviderId::Gemini, 42),
    ]
    .map(|(provider, tokens)| TokenRow {
        day,
        provider,
        model: "none".to_owned(),
        tokens,
    });
    assert_eq!(reports(&rows, day, day + chrono::Days::new(1)), vec![]);
}

/// A new opt-in must wait for a complete day, and a missing archive never
/// initiates a request even when an older consent date is restored.
#[tokio::test(start_paused = true)]
async fn disabled_and_unavailable_history_are_idle() {
    use tokenmon_app::sources::NoHistory;
    let dir = tempfile::tempdir().expect("temp");
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    let settings = Arc::new(tokenmon_core::settings::SettingsFile::in_memory());
    for restored in [false, true] {
        if restored {
            settings.set("leaderboardEnabled", true.into());
            assert!(vault.set(
                &format!("2024-01-01:{}", "ab".repeat(32)),
                "tokenmon.leaderboard.v1"
            ));
        }
        let b = Arc::new(Board::open(vault.clone(), settings.clone()));
        let watcher = b.clone();
        let task = tokio::spawn(async move {
            watcher
                .run_with(Arc::new(NoHistory), |_| async {
                    panic!("unexpected upload")
                })
                .await;
        });
        tokio::task::yield_now().await;
        assert!(b.enable(true));
        tokio::task::yield_now().await;
        tokio::time::advance(std::time::Duration::from_secs(3601)).await;
        tokio::task::yield_now().await;
        assert!(b.enable(false));
        tokio::task::yield_now().await;
        assert!(!task.is_finished());
        task.abort();
    }
}
