//! The `OpenRouter` page: an API key kept in the Keychain and nowhere else,
//! and the figures the desktop's view model draws from it.

mod common;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::{FakeRouter, Phone, fetchers, router_client};
use tokenmon_core::{BoxFuture, ProviderError};
use tokenmon_ios::{Fetchers, KeyError, Source, TokenMon};
use tokenmon_provider_openrouter::{Endpoint, EndpointFetcher};
use tokio::sync::Semaphore;

const KEY: &str = "sk-or-v1-fixture-key-value";

fn answering(router: FakeRouter) -> Fetchers {
    let router = Arc::new(router);
    Fetchers {
        openrouter: Arc::new(move |_| Ok(router_client(router.clone()))),
        ..fetchers()
    }
}

async fn connected(phone: &Phone) -> Arc<TokenMon> {
    let app = phone.open();
    app.save_open_router_key(KEY).expect("a well-formed key");
    app.refresh().await;
    app
}

/// Whether any file under `dir` holds `text`.
fn written(dir: &Path, text: &str) -> bool {
    std::fs::read_dir(dir)
        .expect("a readable folder")
        .map(|entry| entry.expect("a readable entry").path())
        .any(|path| {
            if path.is_dir() {
                return written(&path, text);
            }
            let bytes = std::fs::read(&path).expect("a readable file");
            String::from_utf8_lossy(&bytes).contains(text)
        })
}

fn router_cards(app: &TokenMon) -> usize {
    let cards = app.overview().cards;
    cards
        .iter()
        .filter(|c| c.source == Source::OpenRouter)
        .count()
}

/// With no key the page asks for one and the All page has no card.
#[tokio::test(flavor = "multi_thread")]
async fn without_a_key_the_page_asks_for_one() {
    let app = Phone::new().open();
    app.refresh().await;
    let page = app.open_router_page(false);
    assert!(page.needs_key && !page.key_saved, "{page:?}");
    assert!(page.message.is_some(), "it says what to do");
    assert_eq!(page.stats, []);
    assert_eq!(router_cards(&app), 0);
}

/// Text that is not a key is refused in words that do not repeat it, and
/// nothing is stored.
#[tokio::test(flavor = "multi_thread")]
async fn text_that_is_not_a_key_is_refused() {
    let phone = Phone::new();
    let app = phone.open();
    let KeyError::Refused { reason } = app
        .save_open_router_key("hunter2")
        .expect_err("not an OpenRouter key");
    assert!(!reason.contains("hunter2"), "{reason}");
    assert!(!phone.keychain.text().contains("hunter2"));
    assert!(!app.open_router_page(false).key_saved);
}

/// A Keychain that refuses the write leaves no key behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_write_saves_no_key() {
    let phone = Phone::new();
    let app = phone.open();
    phone.keychain.refuse_writes.store(true, Ordering::SeqCst);
    let KeyError::Refused { reason } = app.save_open_router_key(KEY).expect_err("refused");
    assert!(!reason.contains(KEY), "{reason}");
    assert!(!app.open_router_page(false).key_saved);
}

/// The key goes to the Keychain only; neither folder nor the page holds it, and
/// it is still there after a restart.
#[tokio::test(flavor = "multi_thread")]
async fn the_key_is_kept_in_the_keychain_only() {
    let phone = Phone::new();
    let app = connected(&phone).await;
    assert!(phone.keychain.text().contains(KEY));
    let data = phone.data.as_ref().expect("made by new").path();
    assert!(!written(data, KEY));
    assert!(!written(phone.widget_dir(), KEY));
    let page = app.open_router_page(false);
    assert!(!format!("{page:?}").contains(KEY), "{page:?}");
    drop(app);
    assert!(phone.open().open_router_page(false).key_saved);
}

/// The page carries the budget and the money figures, and the All page a card
/// and the key's weekly reset.
#[tokio::test(flavor = "multi_thread")]
async fn a_saved_key_shows_its_credits() {
    let app = connected(&Phone::new()).await;
    let page = app.open_router_page(false);
    assert!(page.key_saved && !page.needs_key, "{page:?}");
    assert_eq!(page.used_text.as_deref(), Some("25% Used"));
    assert!((page.fraction.expect("a limit") - 0.25).abs() < 1e-9);
    let caption = page.caption.expect("what is left");
    assert!(caption.contains("$75.00 left"), "{caption}");
    let spent_today = page.stats.iter().any(|s| s.value == "$1.25");
    assert!(spent_today, "{:?}", page.stats);
    let overview = app.overview();
    let card = overview
        .cards
        .iter()
        .find(|c| c.source == Source::OpenRouter)
        .expect("a card");
    assert_eq!(card.used_text.as_deref(), Some("25% Used"));
    assert_eq!(card.caption.as_deref(), Some("$75.00 of credits left"));
    let listed = overview
        .resets
        .iter()
        .any(|r| r.source == Source::OpenRouter && r.window == "Weekly");
    assert!(listed, "{:?}", overview.resets);
}

/// Removing the key takes it out of the Keychain, with its figures and card.
#[tokio::test(flavor = "multi_thread")]
async fn removing_the_key_forgets_its_figures() {
    let phone = Phone::new();
    let app = connected(&phone).await;
    app.remove_open_router_key();
    assert!(!phone.keychain.text().contains(KEY));
    let page = app.open_router_page(false);
    assert!(page.needs_key && !page.key_saved, "{page:?}");
    assert_eq!(page.stats, []);
    assert_eq!(router_cards(&app), 0);
}

/// Another key starts without the previous key's figures.
#[tokio::test(flavor = "multi_thread")]
async fn another_key_starts_with_no_figures() {
    let app = connected(&Phone::new()).await;
    app.save_open_router_key("sk-or-v1-second-fixture")
        .expect("a well-formed key");
    assert_eq!(app.open_router_page(false).stats, []);
}

/// Endpoints that answer only once released, and say when they were asked.
struct Held {
    asked: Arc<Semaphore>,
    release: Arc<Semaphore>,
}

impl EndpointFetcher for Held {
    fn fetch(&self, endpoint: Endpoint) -> BoxFuture<'_, Result<Vec<u8>, ProviderError>> {
        Box::pin(async move {
            self.asked.add_permits(1);
            let _released = self.release.acquire().await.expect("never closed");
            FakeRouter::default().fetch(endpoint).await
        })
    }
}

/// Figures that arrive for a key replaced while they were fetched are dropped.
#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_keys_late_figures_are_dropped() {
    let (asked, release) = (Arc::new(Semaphore::new(0)), Arc::new(Semaphore::new(0)));
    let held = Arc::new(Held {
        asked: Arc::clone(&asked),
        release: Arc::clone(&release),
    });
    let app = Phone::new().open_with(Fetchers {
        openrouter: Arc::new(move |_| Ok(router_client(held.clone()))),
        ..fetchers()
    });
    app.save_open_router_key(KEY).expect("a well-formed key");
    let refresh = tokio::spawn({
        let app = Arc::clone(&app);
        async move { app.refresh().await }
    });
    asked.acquire().await.expect("never closed").forget();
    app.save_open_router_key("sk-or-v1-second-fixture")
        .expect("a well-formed key");
    release.add_permits(Semaphore::MAX_PERMITS / 2);
    refresh.await.expect("the refresh ends");
    let page = app.open_router_page(false);
    assert_eq!(page.stats, [], "{page:?}");
}

/// A refused key shows no figures and says why, without the key.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_key_says_why() {
    let phone = Phone::new();
    let app = phone.open_with(answering(FakeRouter {
        refuse: true,
        ..FakeRouter::default()
    }));
    app.save_open_router_key(KEY).expect("a well-formed key");
    app.refresh().await;
    let page = app.open_router_page(false);
    assert_eq!(page.stats, []);
    let message = page.message.expect("a reason");
    assert!(!message.contains(KEY), "{message}");
}

/// A key limit crossing the threshold alerts once, by the desktop's rule.
#[tokio::test(flavor = "multi_thread")]
async fn a_crossed_key_limit_alerts_once() {
    let phone = Phone::new();
    let app = phone.open_with(answering(FakeRouter {
        used: Some(90),
        ..FakeRouter::default()
    }));
    app.save_open_router_key(KEY).expect("a well-formed key");
    app.refresh().await;
    app.set_alerts_enabled(true);
    let due = app.due_alerts();
    assert_eq!(due.len(), 1, "{due:?}");
    assert_eq!(due[0].id, "openrouter-usage-threshold-80");
    assert_eq!(app.due_alerts(), []);
}

/// A failed refresh keeps the last figures and says they are old, on the page
/// that shows no time of its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_refresh_keeps_the_figures_and_says_so() {
    let phone = Phone::new();
    let refuse = Arc::new(AtomicBool::new(false));
    let router = Arc::clone(&refuse);
    let app = phone.open_with(Fetchers {
        openrouter: Arc::new(move |_| {
            Ok(router_client(Arc::new(FakeRouter {
                refuse: router.load(Ordering::SeqCst),
                ..FakeRouter::default()
            })))
        }),
        ..fetchers()
    });
    app.save_open_router_key(KEY).expect("a well-formed key");
    app.refresh().await;
    let read = app.open_router_page(false);
    assert!(
        read.updated_at.is_some() && read.stale.is_none(),
        "{read:?}"
    );
    refuse.store(true, Ordering::SeqCst);
    app.refresh().await;
    let page = app.open_router_page(false);
    assert_eq!(page.stats, read.stats);
    assert!(page.stale.is_some(), "{page:?}");
}
