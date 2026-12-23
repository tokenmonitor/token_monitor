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
    assert_eq!(board.minutes(), 60);
    for minutes in [15, 30, 60] {
        assert!(board.set_minutes(minutes));
        assert_eq!(
            Board::open(vault.clone(), settings.clone()).minutes(),
            minutes
        );
        assert!(!board.status().0);
    }
    assert!(!board.set_minutes(1));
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

/// Send eligible days within the consent window and aggregate private model aliases.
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
        row(today.succ_opt().expect("tomorrow"), "future"),
        row(day.pred_opt().expect("earlier"), "before"),
    ];
    let batches = reports(&rows, day, today);
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[0].0, today);
    assert_eq!(
        batches[1].1,
        vec![
            serde_json::json!({"provider":"claude","model":"claude-opus-4-6","tokens":10}),
            serde_json::json!({"provider":"claude","model":"other","tokens":20})
        ]
    );
    assert_eq!(reports(&rows, day, today + chrono::Days::new(30)), vec![]);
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

/// Only a one-time profile proposal is signed and only the public ID is shared.
#[test]
fn public_links() {
    use ring::signature::{ED25519, UnparsedPublicKey};
    let dir = tempfile::tempdir().expect("temp");
    let board = Board::open(
        Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default()))),
        Arc::new(tokenmon_core::settings::SettingsFile::in_memory()),
    );
    assert_eq!(board.standings_url(), "https://tokenmon.xyz/leaderboard");
    assert!(board.profile_request("").is_none());
    assert!(board.enable(true));
    let id = board.status().1;
    assert_eq!(
        board.standings_url(),
        format!("https://tokenmon.xyz/leaderboard#me={}", &id[..16])
    );
    for invalid in ["a b", "<x>", "abcdefghijklmnopqrstuvwxy"] {
        assert!(board.profile_request(invalid).is_none());
    }
    let req = board
        .profile_request("fox-7_")
        .expect("request")
        .build()
        .expect("POST");
    assert_eq!(req.method(), reqwest::Method::POST);
    assert_eq!(
        req.url().as_str(),
        "https://tokenmon.xyz/api/v1/stats/profile"
    );
    assert_eq!(req.headers()["X-TokenMon-Key"], id);
    let pk = hex::decode(&id).expect("public key");
    let sig = &hex::decode(req.headers()["X-TokenMon-Signature"].as_bytes()).expect("signature");
    let body = req.body().and_then(reqwest::Body::as_bytes).expect("body");
    let key = UnparsedPublicKey::new(&ED25519, pk);
    key.verify(
        &[b"tokenmon.xyz/v1/profile\0".as_slice(), body].concat(),
        sig,
    )
    .expect("profile");
    assert!(
        key.verify(&[b"tokenmon.xyz/v1/stats\0".as_slice(), body].concat(), sig)
            .is_err()
    );
    let value: serde_json::Value = serde_json::from_slice(body).expect("json");
    assert_eq!(value["nickname"], "fox-7_");
    assert!(value["changed_ms"].is_i64());
    assert!(board.enable(false));
    assert!(board.profile_request("fox").is_none());
    assert!(board.profile_request("").is_some());
    assert!(!board.standings_url().contains('#'));
}

/// Observe the real watcher without sending any data outside this process.
#[tokio::test(start_paused = true)]
async fn changed_totals_follow_interval_and_consent() {
    use std::time::Duration;
    use tokenmon_app::sources::HistoryAccess;
    use tokenmon_core::storage::{
        NoopPermissions,
        tokens::{TokenBatch, TokenHistory},
    };
    struct History(TokenHistory);
    impl HistoryAccess for History {
        fn tokens(&self) -> Option<&TokenHistory> {
            Some(&self.0)
        }
        fn snapshots(&self) -> Vec<tokenmon_provider_grok::models::WeeklyUsageSnapshot> {
            vec![]
        }
        fn clear(&self) {}
        fn store_failed(&self) -> bool {
            false
        }
        fn is_dirty(&self) -> bool {
            false
        }
        fn flush(&self) {}
    }
    let dir = tempfile::tempdir().expect("dir");
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    let settings = Arc::new(tokenmon_core::settings::SettingsFile::in_memory());
    settings.set("leaderboardEnabled", true.into());
    let today = chrono::Utc::now().date_naive();
    assert!(vault.set(
        &format!("{today}:{}", "ab".repeat(32)),
        "tokenmon.leaderboard.v1"
    ));
    let board = Arc::new(Board::open(vault, settings));
    let history = Arc::new(History(TokenHistory::open(
        dir.path().join("usage"),
        Arc::new(NoopPermissions),
    )));
    let record = |n| {
        let mut batch = TokenBatch::default();
        batch.add(today, "test", n);
        history.0.record(ProviderId::Claude, batch);
    };
    record(10);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let source = history.clone();
    let watcher = board.clone();
    let task = tokio::spawn(async move {
        watcher
            .run_with(source, |request| {
                let req = request.build().expect("post");
                let data: serde_json::Value = serde_json::from_slice(
                    req.body().and_then(reqwest::Body::as_bytes).expect("body"),
                )
                .expect("json");
                let n = data["rows"][0]["tokens"].as_u64().expect("count");
                tx.send(n).expect("receiver");
                async move {
                    match n {
                        17 => None,
                        18 => Some(reqwest::StatusCode::SERVICE_UNAVAILABLE),
                        _ => Some(reqwest::StatusCode::ACCEPTED),
                    }
                }
            })
            .await;
    });
    tokio::task::yield_now().await;
    assert_eq!(rx.try_recv(), Ok(10));
    record(12);
    tokio::time::advance(Duration::from_secs(3599)).await;
    tokio::task::yield_now().await;
    assert!(rx.try_recv().is_err());
    tokio::time::advance(Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    assert_eq!(rx.try_recv(), Ok(12));
    assert!(board.set_minutes(15));
    tokio::task::yield_now().await;
    assert!(rx.try_recv().is_err());
    record(16);
    tokio::time::advance(Duration::from_mins(15)).await;
    tokio::task::yield_now().await;
    assert_eq!(rx.try_recv(), Ok(16));
    // Missing responses and 503s must not mark a report as delivered.
    for n in [17, 18] {
        record(n);
        for _ in 0..2 {
            tokio::time::advance(Duration::from_mins(15)).await;
            tokio::task::yield_now().await;
            assert_eq!(rx.try_recv(), Ok(u64::try_from(n).expect("positive count")));
        }
    }
    assert!(board.enable(false));
    record(20);
    tokio::time::advance(Duration::from_secs(3600)).await;
    tokio::task::yield_now().await;
    assert!(rx.try_recv().is_err());
    task.abort();
}

/// The model mix is published only with consent, hidden at any time, and
/// remembered only once the service accepts it.
#[tokio::test]
async fn the_model_mix_choice_follows_consent_and_acceptance() {
    let dir = tempfile::tempdir().expect("dir");
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    let board = Arc::new(Board::open(
        vault,
        Arc::new(tokenmon_core::settings::SettingsFile::in_memory()),
    ));
    assert!(board.mix_request(false).is_none(), "no key yet");
    assert!(board.enable(true));
    let body = |request: reqwest::RequestBuilder| -> serde_json::Value {
        let request = request.build().expect("request");
        let body = request
            .body()
            .and_then(reqwest::Body::as_bytes)
            .expect("body");
        serde_json::from_slice(body).expect("json")
    };
    let shown = body(board.mix_request(true).expect("signed"));
    assert_eq!(shown["show_mix"], true);
    assert!(shown.get("nickname").is_none());
    for (accepted, kept) in [(false, false), (true, true)] {
        let sent = board
            .clone()
            .change_mix(true, |_| std::future::ready(accepted))
            .expect("signed");
        assert_eq!(sent.await, accepted);
        assert_eq!(board.shows_mix(), kept);
    }
    let named = body(board.join_request("fern", false).expect("signed"));
    assert_eq!(named["nickname"], "fern");
    assert!(board.join_request("two words", false).is_none());
    assert!(board.enable(false));
    assert!(
        board.mix_request(true).is_none(),
        "publishing needs consent"
    );
    assert!(
        board
            .clone()
            .change_mix(true, |_| std::future::ready(true))
            .is_none()
    );
    let hidden = board
        .clone()
        .change_mix(false, |_| std::future::ready(true))
        .expect("hiding stays possible");
    assert!(hidden.await);
    assert!(!board.shows_mix());
}
