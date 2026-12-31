//! Assembles the whole app over fakes and runs the launch and smoke paths.

use std::sync::Arc;
use std::time::Duration;

use tokenmon_app::app::{App, AppInputs};
use tokenmon_app::smoke::run_refresh_cycle;
use tokenmon_core::alerts::RecordingNotifier;
use tokenmon_core::storage::AppPaths;
use tokenmon_core::{AuthSession, ProviderId, SystemClock};
use tokenmon_platform::secrets::{FakeEncryptor, VaultBacking};
use tokenmon_platform::webauth::{FakeWebAuthHost, Input, ViewKind, WebCookie};
use tokenmon_provider_opencode::db::DataDirEnv;

fn inputs(dir: &std::path::Path) -> AppInputs {
    AppInputs {
        paths: AppPaths::new(dir),
        vault: VaultBacking::EncryptedFile(Arc::new(FakeEncryptor::default())),
        web_host: Arc::new(FakeWebAuthHost::default()),
        notifier: Arc::new(RecordingNotifier::default()),
        clock: Arc::new(SystemClock),
        version: "0.0.0-test".to_owned(),
        home: Some(dir.to_path_buf()),
        claude_config_dir: None,
        opencode_env: DataDirEnv::default(),
    }
}

/// The registry has all seven providers in order and Grokbot shares Cursor's
/// session object.
#[tokio::test]
async fn test_build_registers_every_provider_in_order() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = App::build(inputs(dir.path()), tokio::runtime::Handle::current()).expect("builds");
    let order: Vec<_> = app
        .model
        .registry()
        .entries()
        .iter()
        .map(|e| e.provider)
        .collect();
    assert_eq!(order, ProviderId::USAGE_PROVIDERS);
    assert_eq!(
        app.model
            .registry()
            .sharing_session_with(ProviderId::Cursor)
            .len(),
        2
    );
}

/// Launching, then one refresh cycle signed out, finishes without a network
/// and quits cleanly: this is exactly what `TokenMon.exe --smoke` does.
#[tokio::test]
async fn test_launch_and_signed_out_refresh_cycle_passes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = App::build(inputs(dir.path()), tokio::runtime::Handle::current()).expect("builds");
    let tasks = app.launch();
    let report = run_refresh_cycle(&app.model, Duration::from_secs(20)).await;
    for t in tasks {
        t.abort();
    }
    assert!(report.passed(), "{report:?}");
}

/// The wake gate callbacks pause and resume the model's loops without panic.
#[tokio::test]
async fn test_wake_callbacks_drive_the_model() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = App::build(inputs(dir.path()), tokio::runtime::Handle::current()).expect("builds");
    let cb = app.wake_callbacks();
    (cb.on_sleep)();
    (cb.on_ready)();
    app.model.quit();
}

/// The MCP source prefers the local UTC token archive and filters by provider and age.
#[tokio::test]
async fn archived_usage_reaches_mcp() {
    use tokenmon_core::storage::tokens::TokenBatch;
    use tokenmon_mcp::handler::ReportSource;
    let dir = tempfile::tempdir().expect("tempdir");
    let app = App::build(inputs(dir.path()), tokio::runtime::Handle::current()).expect("build");
    let now = chrono::Utc::now();
    let source = tokenmon_app::mcp::AppReportSource::new(
        app.model.registry().clone(),
        app.settings.clone(),
        Arc::new(tokenmon_core::FixedClock::new(now)),
    );
    assert_eq!(
        source.quota().providers.len(),
        ProviderId::USAGE_PROVIDERS.len()
    );
    assert!(source.history(ProviderId::Claude, 2).is_none());
    let history = app.model.registry().history();
    let archive = history.tokens().expect("app archive");
    let mut batch = TokenBatch::default();
    let day = now.date_naive();
    batch.add(day, "model-a", 42);
    batch.add(day, "model-b", 5);
    batch.add(day - chrono::Days::new(2), "old", 10);
    archive.record(ProviderId::Claude, batch);
    let mut other = TokenBatch::default();
    other.add(day, "private", 1234);
    archive.record(ProviderId::Cursor, other);
    let report = source.history(ProviderId::Claude, 2).expect("report");
    assert_eq!(report.days.len(), 1);
    assert_eq!(report.days[0].tokens, Some(47));
    assert_eq!(report.models.len(), 2);
    assert_eq!(report.models[0].model, "model-a");
    assert_eq!(report.models[0].tokens, Some(42));
    assert!(report.days[0].used_percent.is_none());
}

/// Verify the exact signed request without network access. Retry failed uploads,
/// suppress accepted duplicates, send corrections, and stop at opt-out.
#[tokio::test(start_paused = true)]
async fn signed_upload_lifecycle() {
    use ring::signature::{ED25519, UnparsedPublicKey};
    use tokenmon_app::leaderboard::Board;
    use tokenmon_core::storage::tokens::TokenBatch;
    use tokenmon_platform::secrets::Vault;
    let dir = tempfile::tempdir().expect("tempdir");
    let app = App::build(inputs(dir.path()), tokio::runtime::Handle::current()).expect("build");
    let history = app.model.registry().history();
    let today = chrono::Utc::now().date_naive();
    let record = |n| {
        let mut batch = TokenBatch::default();
        batch.add(today - chrono::Days::new(1), "private-alias", n);
        history
            .tokens()
            .expect("archive")
            .record(ProviderId::Claude, batch);
    };
    record(20);
    let file = Arc::new(tokenmon_core::settings::SettingsFile::in_memory());
    std::fs::create_dir(dir.path().join("keys")).expect("keys");
    let vault = Arc::new(Vault::new(
        dir.path().join("keys"),
        Arc::new(FakeEncryptor::default()),
    ));
    file.set("leaderboardEnabled", true.into());
    let board = Board::open(vault.clone(), file.clone());
    assert!(!board.status().0);
    let first = today - chrono::Days::new(5);
    assert!(vault.set(
        &format!("{first}:{}", "ab".repeat(32)),
        "tokenmon.leaderboard.v1"
    ));
    let board = Arc::new(Board::open(vault, file));
    let key = board.status().1;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let worker = board.clone();
    let archive = history.clone();
    let task = tokio::spawn(async move {
        let calls = std::sync::atomic::AtomicUsize::new(0);
        worker
            .run_with(archive, move |builder| {
                tx.send(builder.build().expect("request"))
                    .expect("receiver");
                let attempt = calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                std::future::ready(Some(if attempt == 0 {
                    reqwest::StatusCode::SERVICE_UNAVAILABLE
                } else {
                    reqwest::StatusCode::ACCEPTED
                }))
            })
            .await;
    });
    tokio::task::yield_now().await;
    let hour = Duration::from_secs(3601);
    for expected in [Some(20), Some(20), None, Some(45), None] {
        if let Some(n) = expected {
            let request = rx.try_recv().expect("scheduled upload");
            assert_eq!(request.url().as_str(), "https://tokenmon.xyz/api/v1/stats");
            assert_eq!(request.headers()["X-TokenMon-Key"], key.as_str());
            let signature =
                hex::decode(request.headers()["X-TokenMon-Signature"].as_bytes()).expect("sig");
            let body = request
                .body()
                .and_then(reqwest::Body::as_bytes)
                .expect("body");
            UnparsedPublicKey::new(&ED25519, hex::decode(&key).expect("key"))
                .verify(
                    &[b"tokenmon.xyz/v1/stats\0".as_slice(), body].concat(),
                    &signature,
                )
                .expect("valid signature");
            let data: serde_json::Value = serde_json::from_slice(body).expect("json");
            assert_eq!(
                data["rows"],
                serde_json::json!([{"provider":"claude","model":"other","tokens":n}])
            );
            if n == 45 {
                assert!(board.enable(false));
                tokio::task::yield_now().await;
                record(70);
            }
        } else {
            assert!(rx.try_recv().is_err());
        }
        // The first idle pass sees no change, then the next pass sees a correction.
        if expected.is_none() && board.status().0 {
            record(45);
        }
        tokio::time::advance(hour).await;
        tokio::task::yield_now().await;
    }
    assert!(!task.is_finished());
    task.abort();
}

/// Asking for a history export while sharing is off ends quietly.
#[tokio::test]
async fn test_history_export_without_sharing_is_quiet() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = App::build(inputs(dir.path()), tokio::runtime::Handle::current()).expect("builds");
    let tasks = app.launch();
    app.send_leaderboard_history();
    tokio::time::sleep(Duration::from_millis(50)).await;
    for t in tasks {
        t.abort();
    }
}

/// A finished sign-in reaches the model, which refreshes the provider.
#[tokio::test]
async fn test_a_finished_sign_in_reaches_the_model() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = Arc::new(FakeWebAuthHost::default());
    let mut parts = inputs(dir.path());
    parts.web_host = host.clone();
    let app = App::build(parts, tokio::runtime::Handle::current()).expect("builds");
    app.signin.start(ProviderId::OpenCode).expect("opens");
    let window = host
        .sessions
        .lock()
        .expect("lock")
        .get("opencode")
        .cloned()
        .expect("window");
    {
        let mut w = window.lock().expect("lock");
        w.set_cookies(vec![WebCookie::new("auth", "token", ".opencode.ai")]);
        for url in [
            "https://opencode.ai/auth/authorize",
            "https://opencode.ai/console/wrk_abc123",
        ] {
            w.send(Input::NavigationFinished {
                view: ViewKind::Main,
                url: url.to_owned(),
            });
        }
        w.advance(Duration::from_secs(5));
    }
    assert!(app.sessions.opencode.state().is_signed_in);
}

/// Recorded token totals make the shared history dirty until they are flushed.
#[tokio::test]
async fn test_recorded_token_totals_make_the_history_dirty() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = App::build(inputs(dir.path()), tokio::runtime::Handle::current()).expect("builds");
    let history = app.model.registry().history();
    assert!(!history.is_dirty());
    let tokens = history.tokens().expect("token history");
    let mut batch = tokenmon_core::storage::tokens::TokenBatch::default();
    batch.add(chrono::Utc::now().date_naive(), "model", 10);
    tokens.record(ProviderId::Claude, batch);
    assert!(history.is_dirty());
    history.flush();
    assert!(!history.is_dirty());
}

/// Signs in to Grok through the sign-in window with a session cookie `value`.
fn sign_in_to_grok(app: &App, host: &FakeWebAuthHost, value: &str) {
    app.signin.start(ProviderId::Grok).expect("opens");
    let window = host
        .sessions
        .lock()
        .expect("lock")
        .get("grok")
        .cloned()
        .expect("window");
    let mut w = window.lock().expect("lock");
    w.set_cookies(vec![WebCookie::new("sso", value, ".grok.com")]);
    for url in ["https://accounts.x.ai/sign-in", "https://grok.com/"] {
        w.send(Input::NavigationFinished {
            view: ViewKind::Main,
            url: url.to_owned(),
        });
    }
    w.advance(Duration::from_secs(5));
}

/// An expired session and a new sign-in, with no sign-out between and no
/// account identity to tell them apart, still ends the sync mark, so a phone's
/// "same account" answer does not carry over to whoever signed in.
#[tokio::test]
async fn test_a_new_sign_in_ends_the_sync_mark() {
    let dir = tempfile::tempdir().expect("tempdir");
    let host = Arc::new(FakeWebAuthHost::default());
    let mut parts = inputs(dir.path());
    parts.web_host = host.clone();
    let app = App::build(parts, tokio::runtime::Handle::current()).expect("builds");
    app.phone_sync.turn_on().expect("on");
    sign_in_to_grok(&app, &host, "first");
    let grok = app.phone_sync.mark(ProviderId::Grok).expect("a mark");
    let claude = app.phone_sync.mark(ProviderId::Claude).expect("a mark");

    sign_in_to_grok(&app, &host, "second");

    assert_ne!(app.phone_sync.mark(ProviderId::Grok), Some(grok));
    assert_eq!(app.phone_sync.mark(ProviderId::Claude), Some(claude));
    app.model.quit();
}
