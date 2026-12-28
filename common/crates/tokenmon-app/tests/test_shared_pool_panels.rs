//! The panels of an account on one shared pool, and of one that is not.
//! Every figure is made up.

use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeZone, Utc};
use tokenmon_app::app::{App, AppInputs};
use tokenmon_app::insights::{InsightSource, pool_values};
use tokenmon_app::model::AppModel;
use tokenmon_app::overview::OverviewStore;
use tokenmon_app::panel::{PanelState, PanelView, ViewEnv, build_view, card_inputs, overview};
use tokenmon_app::registry::{ProviderEntry, ProviderRegistry, SessionKey};
use tokenmon_app::sources::{SnapshotView, ViewSource};
use tokenmon_app::testing::FakePoller;
use tokenmon_core::alerts::RecordingNotifier;
use tokenmon_core::storage::AppPaths;
use tokenmon_core::{ManualClock, ProviderId};
use tokenmon_platform::secrets::{FakeEncryptor, VaultBacking};
use tokenmon_platform::webauth::FakeWebAuthHost;
use tokenmon_provider_grok::shared_pool::{PoolProduct, PoolShare};
use tokenmon_provider_opencode::db::DataDirEnv;
use tokenmon_ui::panels::common::PanelKind;
use tokenmon_ui::panels::events::PanelEvent;
use tokenmon_ui::panels::grokbot_cursor::{
    CursorCostInput, CursorSnapshotInput, GrokbotSnapshotInput,
};
use tokenmon_ui::panels::overview::CardDetail;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0)
        .single()
        .unwrap_or_default()
}

fn resets_at() -> DateTime<Utc> {
    now() + chrono::Duration::days(2)
}

fn build(dir: &std::path::Path) -> Option<App> {
    App::build(
        AppInputs {
            paths: AppPaths::new(dir),
            vault: VaultBacking::EncryptedFile(Arc::new(FakeEncryptor::default())),
            web_host: Arc::new(FakeWebAuthHost::default()),
            notifier: Arc::new(RecordingNotifier::default()),
            clock: Arc::new(ManualClock::new(now())),
            version: "0.0.0-test".to_owned(),
            home: Some(dir.to_path_buf()),
            claude_config_dir: None,
            opencode_env: DataDirEnv::default(),
        },
        tokio::runtime::Handle::current(),
    )
    .ok()
}

fn cost(usd: f64) -> CursorCostInput {
    CursorCostInput {
        metered_cycle_usd: usd,
        cycle_tokens: 100,
        cycle_input_tokens: 60,
        cycle_output_tokens: 40,
    }
}

/// Grok Bot reports the pool; Grok Build its own month and the pool's.
fn registry() -> ProviderRegistry {
    let session = Arc::new(0_u8);
    let entry = |provider, percent| {
        let poller = FakePoller::new(provider);
        poller.set_headline(percent, Some(resets_at()));
        ProviderEntry {
            provider,
            poller,
            session: SessionKey::of(&session),
        }
    };
    let bot: ViewSource = Arc::new(|_| {
        SnapshotView::Grokbot(Some(GrokbotSnapshotInput {
            pool_name: "Weekly".to_owned(),
            used_percent: 48.0,
            has_included_allowance: true,
            resets_at: Some(resets_at()),
            breakdown: None,
            daily: None,
        }))
    });
    let build: ViewSource = Arc::new(|_| {
        SnapshotView::Cursor(Some(CursorSnapshotInput {
            plan_name: "Grok Build Pro".to_owned(),
            pools: Vec::new(),
            resets_at: None,
            daily: None,
            cost: Some(cost(7.2)),
            pool_cost: Some(cost(18.4)),
        }))
    });
    let pool: InsightSource = Arc::new(|_, _| pool_values(None, Some(resets_at()), None));
    ProviderRegistry::new(vec![
        entry(ProviderId::Grok, 11.0),
        entry(ProviderId::Grokbot, 48.0),
        entry(ProviderId::Cursor, 22.0),
    ])
    .with_view(ProviderId::Grokbot, bot)
    .with_view(ProviderId::Cursor, build)
    .with_insight(ProviderId::GrokAll, pool)
}

/// What the four Grok panels and the All tab say.
struct Seen {
    titles: Vec<String>,
    used: Vec<String>,
    cards: Vec<(ProviderId, Option<f64>)>,
    resets: Vec<String>,
}

fn title_and_used(view: &PanelView) -> Option<(String, String)> {
    match view {
        PanelView::Grok(vm) => Some((
            vm.header.title.clone(),
            vm.usage
                .as_ref()
                .map(|u| u.pool_used_text.clone())
                .unwrap_or_default(),
        )),
        PanelView::Grokbot(vm) => Some((
            vm.header.title.clone(),
            vm.usage
                .as_ref()
                .map(|u| u.pool_used_text.clone())
                .unwrap_or_default(),
        )),
        PanelView::Cursor(vm) => Some((
            vm.header.title.clone(),
            vm.usage
                .as_ref()
                .and_then(|u| u.tracks.first())
                .map(|t| t.label.clone())
                .unwrap_or_default(),
        )),
        _ => None,
    }
}

fn seen(shared: bool, tabs: &[ProviderId], combined: bool) -> Option<Seen> {
    let dir = tempfile::tempdir().ok()?;
    let app = build(dir.path())?;
    app.settings.set_shared_pool(shared);
    for tab in [ProviderId::Grokbot, ProviderId::Cursor]
        .into_iter()
        .chain(shared.then_some(ProviderId::Grok))
    {
        app.settings.set_provider_enabled(tab, true).ok()?;
    }
    if shared && !combined {
        app.settings
            .set_provider_enabled(ProviderId::GrokAll, false)
            .ok()?;
    }
    let model = AppModel::new(
        registry(),
        Arc::clone(&app.settings),
        tokio::runtime::Handle::current(),
    );
    let store = OverviewStore::open(dir.path());
    let clock = ManualClock::new(now());
    let env = ViewEnv {
        model: &model,
        sessions: &app.sessions,
        overview: &store,
        version: "1",
        now: now(),
        clock: &clock,
    };
    let state = PanelState::new(ProviderId::Grok);
    let (titles, used) = tabs
        .iter()
        .filter_map(|tab| title_and_used(&build_view(&env, &state, *tab)))
        .unzip();
    let pool_members = card_inputs(&model, &app.sessions, None)
        .into_iter()
        .filter(|c| c.provider.is_in_shared_pool())
        .map(|c| (c.provider, c.percent))
        .collect();
    Some(Seen {
        titles,
        used,
        cards: pool_members,
        resets: overview(&env, &state)
            .next_resets
            .into_iter()
            .map(|r| r.title)
            .collect(),
    })
}

/// With one pool every Grok panel shows the pool's figure under its own name,
/// and the All tab has one Grok card and one reset.
#[tokio::test]
async fn test_shared_pool_heads_every_grok_panel_with_the_pool() {
    let tabs = [
        ProviderId::GrokAll,
        ProviderId::Grok,
        ProviderId::Grokbot,
        ProviderId::Cursor,
    ];
    let Some(seen) = seen(true, &tabs, true) else {
        panic!("app builds");
    };
    assert_eq!(seen.titles, ["Grok", "Grok Chat", "Grok Bot", "Grok Build"]);
    assert_eq!(seen.used, ["48% Used", "48% Used", "48% Used", "Total"]);
    assert_eq!(seen.cards, [(ProviderId::GrokAll, Some(48.0))]);
    assert_eq!(seen.resets, ["Grok"]);
}

/// With the combined tab off, each Grok tab that is on has a card with the
/// pool's figure, and the pool still resets once.
#[tokio::test]
async fn test_shared_pool_without_the_combined_tab_cards_each_product() {
    let Some(seen) = seen(true, &[], false) else {
        panic!("app builds");
    };
    assert_eq!(
        seen.cards,
        [
            (ProviderId::Grok, Some(48.0)),
            (ProviderId::Grokbot, Some(48.0)),
            (ProviderId::Cursor, Some(48.0)),
        ]
    );
    assert_eq!(seen.resets, ["Grok"]);
}

/// Reported shares split the All tab's card in product order, leaving an
/// unused product out.
#[test]
fn test_reported_shares_split_the_pool_card() {
    let share = |product, percent| PoolShare { product, percent };
    let shares = vec![
        share(PoolProduct::Build, 14.0),
        share(PoolProduct::Chat, 0.0),
        share(PoolProduct::Bot, 27.0),
    ];
    let CardDetail::Split(split) = pool_values(Some(shares), None, None).detail else {
        panic!("split");
    };
    assert!(split.of_pool);
    let parts: Vec<_> = split
        .parts
        .iter()
        .map(|p| (p.label.as_str(), p.weight, p.color))
        .collect();
    assert_eq!(
        parts,
        [
            ("Grok Bot", 27.0, Some(PoolProduct::Bot.color())),
            ("Grok Build", 14.0, Some(PoolProduct::Build.color())),
        ]
    );
}

/// Without a shared pool the panels and cards are the separate providers'.
#[tokio::test]
async fn test_separate_limits_keep_their_own_panels_and_cards() {
    let Some(seen) = seen(false, &[ProviderId::Grokbot], false) else {
        panic!("app builds");
    };
    assert_eq!(seen.titles, ["Grokbot"]);
    assert_eq!(
        seen.cards,
        [
            (ProviderId::Grok, Some(11.0)),
            (ProviderId::Cursor, Some(22.0)),
            (ProviderId::Grokbot, Some(48.0)),
        ]
    );
}

/// A pool without a reset or reported shares draws a single bar, counts no
/// spend it has not seen and lists no reset.
#[test]
fn test_pool_without_a_reset_or_shares_invents_neither() {
    let pool = pool_values(None, None, None);
    assert_eq!(pool, tokenmon_app::insights::ProviderInsight::default());
}

/// The week arrows of the combined tab and of Grok Chat move the week both
/// tabs show.
#[tokio::test]
async fn test_week_arrows_page_the_week_of_both_grok_tabs() {
    let Some(dir) = tempfile::tempdir().ok() else {
        panic!("temp dir");
    };
    let Some(app) = build(dir.path()) else {
        panic!("app builds");
    };
    app.settings.set_shared_pool(true);
    let offsets: Arc<Mutex<Vec<i32>>> = Arc::default();
    let log = Arc::clone(&offsets);
    let bot: ViewSource = Arc::new(move |q| {
        if let Ok(mut log) = log.lock() {
            log.push(q.week_offset);
        }
        SnapshotView::Grokbot(None)
    });
    let model = AppModel::new(
        ProviderRegistry::new(Vec::new()).with_view(ProviderId::Grokbot, bot),
        Arc::clone(&app.settings),
        tokio::runtime::Handle::current(),
    );
    let store = OverviewStore::open(dir.path());
    let clock = ManualClock::new(now());
    let env = ViewEnv {
        model: &model,
        sessions: &app.sessions,
        overview: &store,
        version: "1",
        now: now(),
        clock: &clock,
    };
    let mut state = PanelState::new(ProviderId::Grok);
    let asked = |state: &PanelState, tab| {
        if let Ok(mut log) = offsets.lock() {
            log.clear();
        }
        build_view(&env, state, tab);
        offsets.lock().ok().and_then(|log| log.first().copied())
    };
    state.handle(&PanelEvent::PreviousPeriod(ProviderId::GrokAll), &[], &[]);
    assert_eq!(asked(&state, ProviderId::Grok), Some(-1));
    assert_eq!(asked(&state, ProviderId::GrokAll), Some(-1));
    state.handle(&PanelEvent::NextPeriod(ProviderId::GrokAll), &[], &[]);
    assert_eq!(asked(&state, ProviderId::Grok), Some(0));
}

/// Signed out of the pool's session, the combined tab asks for Cursor's.
#[tokio::test]
async fn test_shared_pool_without_figures_asks_for_the_pool_session() {
    let Some(dir) = tempfile::tempdir().ok() else {
        panic!("temp dir");
    };
    let Some(app) = build(dir.path()) else {
        panic!("app builds");
    };
    app.settings.set_shared_pool(true);
    let store = OverviewStore::open(dir.path());
    let clock = ManualClock::new(now());
    let env = ViewEnv {
        model: &app.model,
        sessions: &app.sessions,
        overview: &store,
        version: "1",
        now: now(),
        clock: &clock,
    };
    let state = PanelState::new(ProviderId::GrokAll);
    let PanelView::Grok(vm) = build_view(&env, &state, ProviderId::GrokAll) else {
        panic!("grok view");
    };
    assert_eq!(vm.kind, PanelKind::SignedOut);
    assert_eq!(vm.sign_in.map(|a| a.provider), Some(ProviderId::Cursor));
}

/// The reset titles of the All tab, and how many spend rows it has, with Grok
/// Bot's tab as the only pool tab.
fn overview_of_a_lone_product(registry: ProviderRegistry) -> Option<(Vec<String>, usize)> {
    let dir = tempfile::tempdir().ok()?;
    let app = build(dir.path())?;
    app.settings.set_shared_pool(true);
    app.settings
        .set_provider_enabled(ProviderId::Grokbot, true)
        .ok()?;
    app.settings
        .set_provider_enabled(ProviderId::GrokAll, false)
        .ok()?;
    let model = AppModel::new(
        registry,
        Arc::clone(&app.settings),
        tokio::runtime::Handle::current(),
    );
    let store = OverviewStore::open(dir.path());
    let clock = ManualClock::new(now());
    let env = ViewEnv {
        model: &model,
        sessions: &app.sessions,
        overview: &store,
        version: "1",
        now: now(),
        clock: &clock,
    };
    let vm = overview(&env, &PanelState::new(ProviderId::Grok));
    Some((
        vm.next_resets.into_iter().map(|r| r.title).collect(),
        vm.top_providers.len(),
    ))
}

/// A product tab with neither the combined tab nor Grok Build lists the pool's
/// reset once and no spend, and a pool with nothing to report lists neither.
#[tokio::test]
async fn test_shared_pool_with_one_product_tab_invents_nothing() {
    assert_eq!(
        overview_of_a_lone_product(registry()),
        Some((vec!["Grok".to_owned()], 0))
    );
    let silent = ProviderRegistry::new(registry().entries().to_vec());
    assert_eq!(overview_of_a_lone_product(silent), Some((Vec::new(), 0)));
}
