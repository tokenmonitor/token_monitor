//! The leaderboard's explicit and background uploads, driven through injected
//! transports: nothing here reaches the network.

use std::collections::VecDeque;
use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{Days, NaiveDate, Utc};
use reqwest::StatusCode;
use tokenmon_app::leaderboard::{Board, Consent, manual, upload_history};
use tokenmon_app::sources::{HistoryAccess, NoHistory};
use tokenmon_core::settings::SettingsFile;
use tokenmon_core::storage::NoopPermissions;
use tokenmon_core::storage::tokens::{TokenBatch, TokenHistory, TokenRow};
use tokenmon_core::{ProviderId, tr};
use tokenmon_platform::secrets::{FakeEncryptor, Vault};
use tokenmon_ui::settings::model::ReportOutcome;
use tokio::sync::watch;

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

fn today() -> NaiveDate {
    Utc::now().date_naive()
}

fn ago(days: u64) -> NaiveDate {
    today() - Days::new(days)
}

fn row(day: NaiveDate, tokens: u64) -> TokenRow {
    TokenRow {
        day,
        provider: ProviderId::Claude,
        model: "private".to_owned(),
        tokens,
    }
}

fn consent(first: NaiveDate) -> Arc<Consent> {
    Arc::new(Consent::new(&[7; 32], first).expect("seed"))
}

/// A board that has consented from `first`, or has not consented at all.
fn board(first: Option<NaiveDate>) -> (Arc<Board>, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("dir");
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    let settings = Arc::new(SettingsFile::in_memory());
    if let Some(first) = first {
        settings.set("leaderboardEnabled", true.into());
        assert!(vault.set(
            &format!("{first}:{}", "ab".repeat(32)),
            "tokenmon.leaderboard.v1"
        ));
    }
    (Arc::new(Board::open(vault, settings)), dir)
}

fn history_with(dir: &tempfile::TempDir, days: &[(NaiveDate, u64)]) -> Arc<History> {
    let history = TokenHistory::open(dir.path().join("usage"), Arc::new(NoopPermissions));
    for (day, tokens) in days {
        let mut batch = TokenBatch::default();
        batch.add(*day, "private", i64::try_from(*tokens).expect("tokens"));
        history.record(ProviderId::Claude, batch);
    }
    Arc::new(History(history))
}

/// A transport that answers from a script (accepted once it runs out) and
/// notes the day of every request it was handed.
struct Wire {
    days: Mutex<Vec<String>>,
    answers: Mutex<VecDeque<Option<StatusCode>>>,
}

impl Wire {
    fn new(answers: &[Option<StatusCode>]) -> Self {
        Self {
            days: Mutex::new(Vec::new()),
            answers: Mutex::new(answers.iter().copied().collect()),
        }
    }

    fn send(&self, request: reqwest::RequestBuilder) -> impl Future<Output = Option<StatusCode>> {
        let built = request.build().expect("post");
        let body: serde_json::Value = serde_json::from_slice(
            built
                .body()
                .and_then(reqwest::Body::as_bytes)
                .expect("body"),
        )
        .expect("json");
        self.days
            .lock()
            .expect("days")
            .push(body["day"].as_str().expect("day").to_owned());
        let answer = self
            .answers
            .lock()
            .expect("answers")
            .pop_front()
            .unwrap_or(Some(StatusCode::ACCEPTED));
        async move { answer }
    }

    fn days(&self) -> Vec<String> {
        self.days.lock().expect("days").clone()
    }
}

/// History goes up newest first, one signed day at a time.
#[tokio::test(start_paused = true)]
async fn history_uploads_newest_day_first() {
    let wire = Wire::new(&[]);
    let rows = [row(ago(3), 5), row(ago(1), 7), row(ago(0), 9)];
    upload_history(
        &consent(ago(30)),
        &reqwest::Client::new(),
        &rows,
        today(),
        |r| wire.send(r),
        || async { true },
    )
    .await;
    assert_eq!(wire.days(), [ago(0), ago(1), ago(3)].map(|d| d.to_string()));
}

/// A rejected batch stops the upload instead of skipping ahead.
#[tokio::test(start_paused = true)]
async fn history_stops_at_a_rejected_batch() {
    let wire = Wire::new(&[Some(StatusCode::BAD_REQUEST)]);
    let rows = [row(ago(1), 7), row(ago(0), 9)];
    upload_history(
        &consent(ago(30)),
        &reqwest::Client::new(),
        &rows,
        today(),
        |r| wire.send(r),
        || async { true },
    )
    .await;
    assert_eq!(wire.days(), [ago(0).to_string()]);
}

/// Rate limits, server errors and missing answers retry the same day.
#[tokio::test(start_paused = true)]
async fn history_retries_the_same_batch_until_it_is_queued() {
    let wire = Wire::new(&[
        Some(StatusCode::TOO_MANY_REQUESTS),
        None,
        Some(StatusCode::SERVICE_UNAVAILABLE),
    ]);
    let rows = [row(ago(1), 7), row(ago(0), 9)];
    upload_history(
        &consent(ago(30)),
        &reqwest::Client::new(),
        &rows,
        today(),
        |r| wire.send(r),
        || async { true },
    )
    .await;
    let (newest, older) = (ago(0).to_string(), ago(1).to_string());
    assert_eq!(
        wire.days(),
        [
            newest.clone(),
            newest.clone(),
            newest.clone(),
            newest,
            older
        ]
    );
}

/// Days older than the legacy window wait until the service accepts them.
#[tokio::test(start_paused = true)]
async fn old_history_waits_for_server_support() {
    let wire = Wire::new(&[]);
    let polls = AtomicUsize::new(0);
    let rows = [row(ago(0), 9), row(ago(40), 4)];
    upload_history(
        &consent(ago(60)),
        &reqwest::Client::new(),
        &rows,
        today(),
        |r| wire.send(r),
        || async { polls.fetch_add(1, Ordering::SeqCst) >= 2 },
    )
    .await;
    assert_eq!(polls.load(Ordering::SeqCst), 3);
    assert_eq!(wire.days(), [ago(0).to_string(), ago(40).to_string()]);
}

/// Once the service takes old days, later old days go up without asking again.
#[tokio::test(start_paused = true)]
async fn old_history_asks_the_service_only_until_it_agrees() {
    let wire = Wire::new(&[]);
    let polls = AtomicUsize::new(0);
    let rows = [row(ago(0), 9), row(ago(40), 4), row(ago(41), 3)];
    upload_history(
        &consent(ago(60)),
        &reqwest::Client::new(),
        &rows,
        today(),
        |r| wire.send(r),
        || async {
            polls.fetch_add(1, Ordering::SeqCst);
            true
        },
    )
    .await;
    assert_eq!(polls.load(Ordering::SeqCst), 1);
    assert_eq!(wire.days().len(), 3);
}

/// The explicit report names each outcome of the transport.
#[tokio::test]
async fn manual_report_names_each_transport_outcome() {
    let (tx, _) = watch::channel(Some(consent(ago(1))));
    let rows = [row(today(), 42)];
    for (answer, expected) in [
        (Some(StatusCode::ACCEPTED), ReportOutcome::Queued),
        (Some(StatusCode::BAD_REQUEST), ReportOutcome::Rejected(400)),
        (None, ReportOutcome::Unavailable),
    ] {
        let wire = Wire::new(&[answer]);
        let outcome = manual(
            tx.subscribe(),
            today(),
            async |_| true,
            &rows,
            |r| wire.send(r),
        )
        .await;
        assert_eq!(outcome, expected);
    }
    let wire = Wire::new(&[]);
    assert_eq!(
        manual(
            tx.subscribe(),
            today(),
            async |_| true,
            &[],
            |r| wire.send(r)
        )
        .await,
        ReportOutcome::Empty
    );
    assert_eq!(wire.days(), Vec::<String>::new());
}

/// Withdrawing consent while a prompt or a request is pending drops the report.
#[tokio::test]
async fn manual_report_is_dropped_when_consent_changes_mid_flight() {
    let rows = [row(today(), 42)];
    // While the extra confirmation for a pre-consent day is open.
    let (tx, _) = watch::channel(Some(consent(today() + Days::new(1))));
    let waiting = manual(
        tx.subscribe(),
        today(),
        async |_| std::future::pending().await,
        &rows,
        |_| async { Some(StatusCode::ACCEPTED) },
    );
    let (outcome, ()) = tokio::join!(waiting, async {
        tokio::task::yield_now().await;
        tx.send_replace(None);
    });
    assert_eq!(outcome, ReportOutcome::Unavailable);
    // While a request is in flight.
    let (tx, _) = watch::channel(Some(consent(ago(1))));
    let sending = manual(
        tx.subscribe(),
        today(),
        async |_| true,
        &rows,
        |_| std::future::pending::<Option<StatusCode>>(),
    );
    let (outcome, ()) = tokio::join!(sending, async {
        tokio::task::yield_now().await;
        tx.send_replace(None);
    });
    assert_eq!(outcome, ReportOutcome::Unavailable);
    // A confirmed pre-consent day goes out; a declined one does not.
    let (tx, _) = watch::channel(Some(consent(today() + Days::new(1))));
    let wire = Wire::new(&[]);
    assert_eq!(
        manual(
            tx.subscribe(),
            today(),
            async |question| {
                assert!(question.contains(&tr!(
                    "Share all of today’s UTC usage, including before you opted in?"
                )));
                true
            },
            &rows,
            |r| wire.send(r)
        )
        .await,
        ReportOutcome::Queued
    );
    assert_eq!(wire.days(), [today().to_string()]);
}

/// Sending today's usage never reaches the network without consent, history or data.
#[tokio::test]
async fn sending_today_needs_consent_history_and_data() {
    let (off, dir) = board(None);
    let history = history_with(&dir, &[(today(), 10)]);
    assert_eq!(
        off.send_today(Arc::new(NoHistory)).await,
        ReportOutcome::Unavailable
    );
    assert_eq!(off.send_today(history).await, ReportOutcome::Unavailable);
    let (on, dir) = board(Some(ago(1)));
    assert_eq!(
        on.send_today(Arc::new(NoHistory)).await,
        ReportOutcome::Unavailable
    );
    assert_eq!(
        on.send_today(history_with(&dir, &[])).await,
        ReportOutcome::Empty
    );
}

/// The one-shot history export is idle without consent, finishes when there is
/// nothing to send, and stops when consent is withdrawn before it starts.
#[tokio::test]
async fn history_export_is_idle_empty_or_cancelled_without_a_request() {
    let (off, dir) = board(None);
    off.backfill(history_with(&dir, &[(today(), 10)])).await;
    let (on, dir) = board(Some(ago(1)));
    on.backfill(Arc::new(NoHistory)).await;
    on.backfill(history_with(&dir, &[])).await;
    let pending = on.backfill(history_with(&dir, &[(ago(2), 10), (today(), 5)]));
    assert!(on.enable(false));
    pending.await;
}

/// Naming a nickname needs sharing on; removing one stays possible afterwards.
#[tokio::test]
async fn nickname_requests_follow_consent() {
    let (board, _dir) = board(None);
    assert!(board.profile_request("fox").is_none(), "no identity yet");
    assert!(board.enable(true));
    assert!(board.profile_request("fox").is_some());
    assert!(board.profile_request("not a name!").is_none());
    assert!(board.enable(false));
    assert!(board.profile_request("fox").is_none(), "sharing is off");
    assert!(
        board.profile_request("").is_some(),
        "removal stays possible"
    );
}

/// A key that exists but is not consenting right now can only remove a name.
#[test]
fn nickname_requests_need_the_key_to_be_consenting() {
    let dir = tempfile::tempdir().expect("dir");
    let vault = Arc::new(Vault::new(dir.path(), Arc::new(FakeEncryptor::default())));
    assert!(vault.set(
        &format!("{}:{}", ago(30), "ab".repeat(32)),
        "tokenmon.leaderboard.v1"
    ));
    let board = Board::open(vault, Arc::new(SettingsFile::in_memory()));
    assert!(!board.status().0);
    assert!(board.profile_request("fox").is_none());
    assert!(board.profile_request("").is_some());
}
