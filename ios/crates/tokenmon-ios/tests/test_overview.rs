//! The All page the phone draws: a card per plan and the next resets.

mod common;

use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, TimeZone as _, Utc};
use common::{Phone, fetchers, sign_in, state_of};
use tokenmon_core::{BoxFuture, Clock, ManualClock, ProviderError};
use tokenmon_ios::{Fetchers, Plan, Source};
use tokenmon_provider_chatgpt::client::Fetch;
use tokenmon_provider_chatgpt::{UsageResponse, UsageWindow};
use tokenmon_provider_claude::{ClaudeUsageResponse, ClaudeUsageWindow};
use tokenmon_provider_grok::models::{ProductUsage, WeeklyUsageSnapshot};
use tokenmon_provider_grok::poller::GrokFetch;

/// A Grok week whose used share the test raises between reads.
struct Rising {
    clock: Arc<ManualClock>,
    used: Arc<Mutex<f64>>,
}

impl GrokFetch for Rising {
    fn fetch(
        &self,
        _cookie_header: String,
        _account_email: Option<String>,
    ) -> BoxFuture<'_, Result<WeeklyUsageSnapshot, ProviderError>> {
        let used = *self.used.lock().unwrap_or_else(PoisonError::into_inner);
        let snapshot = WeeklyUsageSnapshot::new(self.clock.now(), used);
        Box::pin(async move { Ok(snapshot) })
    }
}

fn minute(minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, 11, 12, minute, 0)
        .single()
        .expect("a valid date")
}

/// Before any sign-in every card asks for one and nothing else is listed.
#[tokio::test(flavor = "multi_thread")]
async fn signed_out_cards_ask_for_a_sign_in() {
    let phone = Phone::new();
    let page = phone.open().overview();
    assert_eq!(page.cards.len(), 3);
    assert!(page.cards.iter().all(|c| c.sign_in.is_some()), "{page:?}");
    assert!(page.cards.iter().all(|c| c.used_text.is_none()), "{page:?}");
    assert_eq!(page.resets, []);
    assert_eq!(page.hours, []);
    assert!(page.empty.is_some(), "the chart says why it is empty");
}

/// A signed-in plan's card carries its weekly figure, and its windows are
/// listed soonest first.
#[tokio::test(flavor = "multi_thread")]
async fn a_signed_in_plan_has_its_figure_and_resets() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    let page = app.overview();
    // The cards follow core's order: Grok, then Claude.
    let claude = &page.cards[1];
    assert_eq!(claude.source, Source::Plan { plan: Plan::Claude });
    assert_eq!(claude.used_text.as_deref(), Some("62% Used"));
    assert!((claude.fraction - 0.62).abs() < 1e-9);
    assert_eq!(claude.sign_in, None);
    // The card and the plan's page word the reset alike.
    let dashboard = app.dashboard();
    let weekly = state_of(&dashboard.plans, Plan::Claude).headline();
    assert_eq!(claude.caption, weekly.expect("a week").caption);
    let resets: Vec<_> = page.resets.iter().map(|r| (r.source, &*r.window)).collect();
    assert_eq!(
        resets,
        [
            (Source::Plan { plan: Plan::Claude }, "5-Hour Window"),
            (Source::Plan { plan: Plan::Claude }, "Weekly")
        ]
    );
}

/// Use seen to rise between two reads is drawn in today's hour.
#[tokio::test(flavor = "multi_thread")]
async fn a_rise_between_reads_is_drawn_in_todays_hours() {
    let phone = Phone::new();
    let clock = Arc::new(ManualClock::new(minute(0)));
    let used = Arc::new(Mutex::new(10.0));
    let rising = Fetchers {
        grok: Arc::new(Rising {
            clock: Arc::clone(&clock),
            used: Arc::clone(&used),
        }),
        ..fetchers()
    };
    let app = phone.open_at(&(Arc::clone(&clock) as Arc<dyn Clock>), rising);
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);
    app.refresh().await;
    clock.set(minute(5));
    *used.lock().unwrap_or_else(PoisonError::into_inner) = 12.0;
    app.refresh().await;
    let page = app.overview();
    assert_eq!(page.empty, None);
    let shown: Vec<_> = page.legend.iter().map(|l| &*l.title).collect();
    assert_eq!(shown, ["Grok"]);
    let bars = page.hours.iter().filter(|h| !h.segments.is_empty()).count();
    assert_eq!(bars, 1);
    let labels: Vec<&str> = page
        .hours
        .iter()
        .filter_map(|h| h.label.as_deref())
        .collect();
    assert!(labels[0].ends_with("am"), "{labels:?}");
    assert!(labels[labels.len() - 1].ends_with("pm"), "{labels:?}");
    app.sign_out(Plan::Grok);
    assert_eq!(app.overview().hours, []);
}

/// `ChatGPT` with these two windows, each given by its length in seconds.
fn chatgpt_windows(primary: Option<i64>, secondary: Option<i64>) -> Fetchers {
    Fetchers {
        chatgpt: Arc::new(move |_, _| {
            Box::pin(async move {
                let window = |window_seconds, day| UsageWindow {
                    used_percent: 10.0,
                    resets_at: Some(Utc::now() + chrono::Duration::days(day)),
                    window_seconds,
                };
                Ok(Fetch {
                    response: UsageResponse {
                        plan_name: None,
                        allowed: true,
                        limit_reached: false,
                        primary: Some(window(primary, 1)),
                        secondary: Some(window(secondary, 2)),
                        saved_resets: None,
                    },
                    fetched_at: Utc::now(),
                    set_cookie_headers: Vec::new(),
                })
            })
        }),
        ..fetchers()
    }
}

async fn chatgpt_reset_windows(fetchers: Fetchers) -> Vec<String> {
    let phone = Phone::new();
    let app = phone.open_with(fetchers);
    sign_in(&app.sign_in(Plan::ChatGpt), Plan::ChatGpt);
    app.refresh().await;
    app.overview()
        .resets
        .into_iter()
        .map(|r| r.window)
        .collect()
}

/// A window of a day or less is listed as the five-hour one, and a longer or
/// unmeasured one as weekly, as on the desktop.
#[tokio::test(flavor = "multi_thread")]
async fn chatgpt_windows_are_named_by_their_length() {
    let windows = chatgpt_reset_windows(chatgpt_windows(Some(86_400), Some(2_592_000))).await;
    assert_eq!(windows, ["5-Hour Window", "Weekly"]);
    let windows = chatgpt_reset_windows(chatgpt_windows(None, Some(604_800))).await;
    assert_eq!(windows, ["Weekly"]);
}

/// Claude with its five-hour window used up, ending at [`reset_at`].
fn used_up() -> Fetchers {
    Fetchers {
        claude: Arc::new(|_| {
            Box::pin(async {
                let response = ClaudeUsageResponse {
                    five_hour: Some(ClaudeUsageWindow {
                        used_percent: 100.0,
                        resets_at: Some(minute(50)),
                        scope_name: None,
                    }),
                    seven_day: None,
                    saved_resets: None,
                };
                Ok((response, minute(0)))
            })
        }),
        ..fetchers()
    }
}

/// A used-up window's countdown is worded for the moment it is read.
#[tokio::test(flavor = "multi_thread")]
async fn a_countdown_is_worded_for_the_moment_it_is_read() {
    let phone = Phone::new();
    let clock = Arc::new(ManualClock::new(minute(0)));
    let app = phone.open_at(&(Arc::clone(&clock) as Arc<dyn Clock>), used_up());
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    let first = app.limits(Plan::Claude)[0].caption.clone();
    clock.set(minute(20));
    let later = app.limits(Plan::Claude)[0].caption.clone();
    assert!(first.is_some() && first != later, "{first:?} {later:?}");
}

/// The products of one Grok week, as grok.com reports them.
struct Products;

impl GrokFetch for Products {
    fn fetch(
        &self,
        _cookie_header: String,
        _account_email: Option<String>,
    ) -> BoxFuture<'_, Result<WeeklyUsageSnapshot, ProviderError>> {
        let mut snapshot = WeeklyUsageSnapshot::new(Utc::now(), 32.0);
        snapshot.products = vec![
            ProductUsage::new("build", "Grok Build", 1.0),
            ProductUsage::new("chat", "Chat", 2.0),
            ProductUsage::new("grokbot", "Grok Bot", 28.0),
            ProductUsage::new("imagine", "Imagine", 1.0),
        ];
        Box::pin(async move { Ok(snapshot) })
    }
}

/// Grok's card splits its pool as the desktop's does: Grok takes in Chat and
/// Imagine, and Grok Bot and Grok Build follow. The other cards stay one bar.
#[tokio::test(flavor = "multi_thread")]
async fn groks_card_is_split_by_product_as_on_the_desktop() {
    let phone = Phone::new();
    let app = phone.open_with(Fetchers {
        grok: Arc::new(Products),
        ..fetchers()
    });
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    let page = app.overview();
    let card = |plan| {
        let source = Source::Plan { plan };
        page.cards
            .iter()
            .find(|c| c.source == source)
            .expect("a card")
    };
    let split = card(Plan::Grok).split.as_ref().expect("a split");
    let legend: Vec<_> = split.legend.iter().map(|s| (&*s.name, &*s.value)).collect();
    assert_eq!(
        legend,
        [("Grok", "3%"), ("Grok Bot", "28%"), ("Grok Build", "1%")]
    );
    let colors: Vec<_> = split.bar.iter().filter_map(|part| part.color).collect();
    assert_eq!(
        colors,
        split.legend.iter().map(|s| s.color).collect::<Vec<_>>()
    );
    let filled: f64 = split
        .bar
        .iter()
        .filter(|part| part.color.is_some())
        .map(|part| part.fraction)
        .sum();
    assert!((filled - 0.32).abs() < 0.02, "{filled}");
    assert_eq!(card(Plan::Claude).split, None);
    assert_eq!(card(Plan::ChatGpt).split, None);
}
