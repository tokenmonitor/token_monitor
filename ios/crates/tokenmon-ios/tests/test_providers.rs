//! The provider switches: what an off provider loses, and what turns one on.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use common::{Phone, fetchers, sign_in, state_of};
use tokenmon_ios::{Fetchers, Plan, Source, TokenMon, snapshot};
use tokenmon_provider_grok::poller::GrokFetch;

const KEY: &str = "sk-or-v1-fixture-key";
const CLAUDE: Source = Source::Plan { plan: Plan::Claude };
const CHATGPT: Source = Source::Plan {
    plan: Plan::ChatGpt,
};
const GROK: Source = Source::Plan { plan: Plan::Grok };

/// The providers on, in order.
fn on(app: &TokenMon) -> Vec<Source> {
    let providers = app.dashboard().providers;
    providers
        .into_iter()
        .filter(|p| p.on)
        .map(|p| p.source)
        .collect()
}

async fn signed_in(phone: &Phone, plans: &[Plan]) -> Arc<TokenMon> {
    let app = phone.open();
    for &plan in plans {
        sign_in(&app.sign_in(plan), plan);
    }
    app.refresh().await;
    app
}

/// The switches are listed in core's order, all on before the first run ends.
#[tokio::test(flavor = "multi_thread")]
async fn switches_follow_cores_order() {
    let app = Phone::new().open();
    let listed: Vec<Source> = app.dashboard().providers.iter().map(|p| p.source).collect();
    assert_eq!(listed, [GROK, CLAUDE, CHATGPT, Source::OpenRouter]);
    assert_eq!(on(&app), listed);
}

/// Ending the first run leaves on only what was signed in to.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_install_keeps_the_signed_in_providers_on() {
    let app = signed_in(&Phone::new(), &[Plan::Claude]).await;
    let dashboard = app.finish_setup();
    assert_eq!(on(&app), [CLAUDE]);
    assert!(
        dashboard
            .providers
            .iter()
            .any(|p| p.source == CLAUDE && p.locked)
    );
}

/// A sign-in or a saved key turns its provider on.
#[tokio::test(flavor = "multi_thread")]
async fn signing_in_turns_a_provider_on() {
    let app = signed_in(&Phone::new(), &[Plan::Claude]).await;
    app.finish_setup();
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);
    app.save_open_router_key(KEY).expect("a well-formed key");
    assert_eq!(on(&app), [GROK, CLAUDE, Source::OpenRouter]);
}

/// The only provider on cannot be turned off.
#[tokio::test(flavor = "multi_thread")]
async fn one_provider_stays_on() {
    let app = signed_in(&Phone::new(), &[Plan::Claude]).await;
    app.finish_setup();
    app.set_provider_on(CLAUDE, false);
    assert_eq!(on(&app), [CLAUDE]);
}

/// An off provider has no card, reset, hours, alert or widget figures, stays
/// signed in, and keeps its switch across a restart.
#[tokio::test(flavor = "multi_thread")]
async fn an_off_provider_is_left_out_but_stays_signed_in() {
    let phone = Phone::new();
    let app = signed_in(&phone, &[Plan::Claude, Plan::Grok]).await;
    app.save_open_router_key(KEY).expect("a well-formed key");
    app.refresh().await;
    app.finish_setup();
    app.set_alerts_enabled(true);
    app.set_alert_percent(50);

    app.set_provider_on(CLAUDE, false);
    app.set_provider_on(Source::OpenRouter, false);
    let dashboard = app.dashboard();

    assert!(state_of(&dashboard.plans, Plan::Claude).signed_in);
    let page = app.overview();
    assert_eq!(
        page.cards.iter().map(|c| c.source).collect::<Vec<_>>(),
        [GROK]
    );
    assert!(page.resets.iter().all(|r| r.source == GROK), "{page:?}");
    assert!(page.legend.iter().all(|l| l.title != "Claude"), "{page:?}");
    assert!(app.due_alerts().iter().all(|a| !a.title.contains("Claude")));
    let widget = snapshot::read(phone.widget_dir()).expect("written");
    let off: Vec<&str> = widget
        .plans
        .iter()
        .filter(|p| p.off)
        .map(|p| p.plan.as_str())
        .collect();
    assert_eq!(off, ["claude", "chatgpt"]);
    drop(app);
    assert_eq!(on(&phone.open()), [GROK]);
}

/// A Grok fetch that counts its requests.
struct CountedGrok {
    asked: Arc<AtomicU32>,
    inner: Arc<dyn GrokFetch>,
}

impl GrokFetch for CountedGrok {
    fn fetch(
        &self,
        cookie_header: String,
        account_email: Option<String>,
    ) -> tokenmon_core::BoxFuture<
        '_,
        Result<tokenmon_provider_grok::models::WeeklyUsageSnapshot, tokenmon_core::ProviderError>,
    > {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.inner.fetch(cookie_header, account_email)
    }
}

/// No request is made for a provider that is off.
#[tokio::test(flavor = "multi_thread")]
async fn an_off_provider_is_not_fetched() {
    let asked = Arc::new(AtomicU32::new(0));
    let app = Phone::new().open_with(Fetchers {
        grok: Arc::new(CountedGrok {
            asked: Arc::clone(&asked),
            inner: fetchers().grok,
        }),
        ..fetchers()
    });
    sign_in(&app.sign_in(Plan::Grok), Plan::Grok);
    app.set_provider_on(GROK, false);
    app.refresh().await;
    assert_eq!(asked.load(Ordering::SeqCst), 0);
    app.set_provider_on(GROK, true);
    app.refresh().await;
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}
