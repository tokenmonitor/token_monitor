//! Panel content: builds every panel's view model from live model state and
//! turns the user's panel actions into app actions (spec 04 section 3).
//!
//! Portable; the Slint windows live in `shell`. [`PanelState`] holds what the
//! panels remember between redraws (selected tab, browsed period, "View all",
//! the OpenRouter key draft); [`PanelState::handle`] is the pure reducer from
//! a [`PanelEvent`] to the [`Action`]s the shell executes.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use tokenmon_core::settings::{PanelSection, Settings};
use tokenmon_core::usage::Calendar;
use tokenmon_core::{Clock, ProviderId};
use tokenmon_ui::kit::breakdown::BreakdownItem;
use tokenmon_ui::panels::claude_chatgpt::{
    ChatGptInput, ClaudeInput, ClaudePanelVm, build_chatgpt, build_claude,
};
use tokenmon_ui::panels::common::{
    PanelContext, PanelVm, ProviderStatus, week_next, week_previous,
};
use tokenmon_ui::panels::events::PanelEvent;
use tokenmon_ui::panels::gemini::{ANTIGRAVITY_URL, GeminiInput, GeminiUsage, build_gemini};
use tokenmon_ui::panels::grok::{GrokInput, GrokUsage, build as build_grok};
use tokenmon_ui::panels::grokbot_cursor::{
    CursorInput, CursorUsage, GrokbotInput, GrokbotUsage, build_cursor, build_grokbot,
};
use tokenmon_ui::panels::opencode_openrouter::{
    OpenCodeInput, OpenCodeUsage, OpenRouterInput, OpenRouterPanelVm, build_opencode,
    build_openrouter,
};
use tokenmon_ui::panels::overview::{
    CardAction, CardDetail, OverviewCardInput, OverviewCardVm, OverviewInput, OverviewPanelVm,
    build_overview,
};
use tokenmon_ui::panels::shared_pool::{
    PoolBuildInput, PoolInput, PoolTabInput, build_pool_build, build_pool_tab,
};
use tokenmon_ui::panels::switcher::{RowVm, tab_provider};

use crate::model::AppModel;
use crate::overview::{OverviewStore, today_series};
use crate::sessions::Sessions;
use crate::sources::{SnapshotView, ViewQuery};

/// Everything the panels read.
pub struct ViewEnv<'a> {
    /// The lifecycle model (registry and settings).
    pub model: &'a AppModel,
    /// Credential sessions.
    pub sessions: &'a Sessions,
    /// Overview history.
    pub overview: &'a OverviewStore,
    /// App version for the Overview header.
    pub version: &'a str,
    /// Current instant.
    pub now: DateTime<Utc>,
    /// Local offset source (DST aware).
    pub clock: &'a dyn Clock,
}

/// One provider's panel, built and ready to apply to its window.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelView {
    /// The Overview.
    Overview(OverviewPanelVm),
    /// Grok.
    Grok(PanelVm<GrokUsage>),
    /// Grokbot.
    Grokbot(PanelVm<GrokbotUsage>),
    /// Cursor.
    Cursor(PanelVm<CursorUsage>),
    /// Claude.
    Claude(ClaudePanelVm),
    /// ChatGPT.
    ChatGpt(PanelVm<tokenmon_ui::panels::claude_chatgpt::ChatGptUsage>),
    /// OpenCode.
    OpenCode(PanelVm<OpenCodeUsage>),
    /// OpenRouter.
    OpenRouter(OpenRouterPanelVm),
    /// Gemini.
    Gemini(PanelVm<GeminiUsage>),
}

impl PanelView {
    /// The provider whose body this view fills.
    pub fn provider(&self) -> ProviderId {
        match self {
            Self::Overview(_) => ProviderId::Overview,
            Self::Grok(_) => ProviderId::Grok,
            Self::Grokbot(_) => ProviderId::Grokbot,
            Self::Cursor(_) => ProviderId::Cursor,
            Self::Claude(_) => ProviderId::Claude,
            Self::ChatGpt(_) => ProviderId::ChatGpt,
            Self::OpenCode(_) => ProviderId::OpenCode,
            Self::OpenRouter(_) => ProviderId::OpenRouter,
            Self::Gemini(_) => ProviderId::Gemini,
        }
    }
}

/// What the shell does after a panel action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Rebuild and re-apply the current panel.
    Redraw,
    /// Switch to this tab.
    Show(ProviderId),
    /// Open the Settings window.
    OpenSettings,
    /// Ask "are you sure?", then quit TokenMon.
    Quit,
    /// Open this provider's sign-in window.
    SignIn(ProviderId),
    /// Sign this provider out.
    SignOut(ProviderId),
    /// Flip a collapsible section and redraw.
    ToggleSection(PanelSection),
    /// Store this OpenRouter key.
    SubmitApiKey(String),
    /// Act on the available update: install it (macOS) or open the download
    /// page (Windows, Linux).
    Update,
    /// Open this URL in the default browser.
    OpenUrl(&'static str),
    /// Open the leaderboard and attempt a throttled upload if sharing is on.
    OpenLeaderboard,
}

/// What the panels remember between redraws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanelState {
    /// The tab on screen.
    pub selected: ProviderId,
    offsets: BTreeMap<ProviderId, i32>,
    show_all: BTreeSet<ProviderId>,
    /// Text typed in the OpenRouter key field.
    pub key_draft: String,
    /// `Replace API Key…` was chosen.
    pub replacing_key: bool,
    /// The last key-save failure.
    pub key_error: Option<String>,
}

impl PanelState {
    /// Starts on `selected`.
    pub fn new(selected: ProviderId) -> Self {
        Self {
            selected,
            offsets: BTreeMap::new(),
            show_all: BTreeSet::new(),
            key_draft: String::new(),
            replacing_key: false,
            key_error: None,
        }
    }

    /// Returns every chart to its current period (the day rolled over, so
    /// "today" is a different date).
    pub fn reset_offsets(&mut self) {
        self.offsets.clear();
    }

    /// The browsed period of `provider` (`0` current, negative earlier).
    pub fn offset(&self, provider: ProviderId) -> i32 {
        self.offsets.get(&provider).copied().unwrap_or(0)
    }

    /// Whether the models list shows every row for `provider`.
    pub fn shows_all(&self, provider: ProviderId) -> bool {
        self.show_all.contains(&provider)
    }

    /// Reducer from a panel event to the actions the shell runs. `rows` is the
    /// applied switcher grid and `cards` the applied Overview cards (events
    /// carry raw indices).
    pub fn handle(
        &mut self,
        event: &PanelEvent,
        rows: &[RowVm],
        cards: &[OverviewCardVm],
    ) -> Vec<Action> {
        match event {
            PanelEvent::OpenSettings => vec![Action::OpenSettings],
            PanelEvent::Quit => vec![Action::Quit],
            PanelEvent::SelectTab { row, col } => tab_provider(rows, *row, *col)
                .map(Action::Show)
                .into_iter()
                .collect(),
            // Gemini has no sign-in window: its button opens the Antigravity CLI page.
            PanelEvent::SignIn(ProviderId::Gemini) => vec![Action::OpenUrl(ANTIGRAVITY_URL)],
            PanelEvent::SignIn(p) | PanelEvent::SignInAgain(p) => vec![Action::SignIn(*p)],
            PanelEvent::SignOut(p) => vec![Action::SignOut(*p)],
            PanelEvent::PreviousPeriod(p) => self.page(*p, week_previous),
            PanelEvent::NextPeriod(p) => self.page(*p, week_next),
            PanelEvent::ToggleModelsSection(p) => {
                section(*p).map(Action::ToggleSection).into_iter().collect()
            }
            PanelEvent::ToggleShowAllModels(p) => {
                if !self.show_all.remove(p) {
                    self.show_all.insert(*p);
                }
                vec![Action::Redraw]
            }
            PanelEvent::OverviewSignIn(i) => cards
                .get(*i)
                .and_then(|c| c.sign_in.as_ref())
                .map(|(_, a)| match a {
                    CardAction::OpenSignIn(p) => Action::SignIn(*p),
                    CardAction::SelectTab(p) => Action::Show(*p),
                })
                .into_iter()
                .collect(),
            PanelEvent::OverviewSignOut(i) => cards
                .get(*i)
                .and_then(|c| c.sign_out)
                .map(Action::SignOut)
                .into_iter()
                .collect(),
            PanelEvent::ApiKeyEdited(text) => {
                self.key_draft.clone_from(text);
                Vec::new()
            }
            PanelEvent::SubmitApiKey(key) => vec![Action::SubmitApiKey(key.clone())],
            PanelEvent::Donate => vec![Action::OpenUrl(crate::SUPPORT_URL)],
            PanelEvent::OpenLeaderboard => vec![Action::OpenLeaderboard],
            PanelEvent::UpdatePressed => vec![Action::Update],
            PanelEvent::ManageResets(p) => p
                .resets_page_url()
                .map(Action::OpenUrl)
                .into_iter()
                .collect(),
            PanelEvent::ReplaceApiKey => {
                self.replacing_key = true;
                vec![Action::Redraw]
            }
        }
    }

    fn page(&mut self, provider: ProviderId, step: fn(i32) -> i32) -> Vec<Action> {
        let next = step(self.offset(provider));
        self.offsets.insert(provider, next);
        vec![Action::Redraw]
    }

    /// Records the outcome of storing an OpenRouter key: success leaves the
    /// replace flow and clears the field, failure keeps the draft and shows
    /// the reason.
    pub fn key_saved(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.key_draft.clear();
                self.replacing_key = false;
                self.key_error = None;
            }
            Err(message) => self.key_error = Some(message),
        }
    }
}

fn section(provider: ProviderId) -> Option<PanelSection> {
    match provider {
        ProviderId::Claude => Some(PanelSection::ClaudeModels),
        ProviderId::OpenCode => Some(PanelSection::OpenCodeModels),
        _ => None,
    }
}

/// Stores an OpenRouter key through the API-key session and records the result
/// in `state`. Returns whether the key was accepted.
pub fn commit_api_key(state: &mut PanelState, sessions: &Sessions, key: &str) -> bool {
    let result = sessions
        .openrouter
        .save_api_key(key)
        .map_err(|e| e.to_string());
    let ok = result.is_ok();
    state.key_saved(result);
    ok
}

fn status(env: &ViewEnv<'_>, provider: ProviderId) -> ProviderStatus {
    let auth = env.sessions.auth_state(provider);
    let poller = env.model.registry().entry(provider).map(|e| &e.poller);
    ProviderStatus {
        needs_sign_in: auth.needs_sign_in,
        has_auth_error: auth.last_auth_error.is_some(),
        is_refreshing: false,
        last_error: env
            .sessions
            .sign_in_error(provider)
            .filter(|_| !auth.is_signed_in)
            .or_else(|| poller.and_then(|p| p.last_error()).map(|e| e.to_string())),
        last_refreshed_at: poller.and_then(|p| p.last_refreshed_at()),
    }
}

fn snapshot_view(
    env: &ViewEnv<'_>,
    state: &PanelState,
    settings: &Settings,
    provider: ProviderId,
) -> Option<SnapshotView> {
    source_view(env, state, settings, provider, state.offset(provider))
}

/// `provider`'s data with its chart on `week_offset`.
fn source_view(
    env: &ViewEnv<'_>,
    state: &PanelState,
    settings: &Settings,
    provider: ProviderId,
    week_offset: i32,
) -> Option<SnapshotView> {
    let source = env.model.registry().view(provider)?;
    Some(source(&ViewQuery {
        now: env.now,
        clock: env.clock,
        week_offset,
        show_all_models: state.shows_all(provider),
        settings: settings.clone(),
    }))
}

/// The shared pool's figures, read from Grok Bot, with the chart on the week
/// `tab` is browsing, and Grok Bot's breakdown.
fn pool_reading(
    env: &ViewEnv<'_>,
    state: &PanelState,
    settings: &Settings,
    tab: ProviderId,
) -> (Option<PoolInput>, Vec<BreakdownItem>) {
    let source = settings.headline_source(tab);
    // Both Grok tabs page with the same arrows, which carry the combined tab.
    let pager = match tab {
        ProviderId::Grok => ProviderId::GrokAll,
        other => other,
    };
    match source_view(env, state, settings, source, state.offset(pager)) {
        Some(SnapshotView::Grokbot(Some(s))) => (
            Some(PoolInput {
                used_percent: s.used_percent,
                resets_at: s.resets_at,
                daily: s.daily,
            }),
            s.breakdown.unwrap_or_default(),
        ),
        _ => (None, Vec::new()),
    }
}

/// The combined Grok tab or Grok Chat of a shared pool.
fn pool_tab(
    env: &ViewEnv<'_>,
    state: &PanelState,
    settings: &Settings,
    tab: ProviderId,
    ctx: &PanelContext,
) -> PanelVm<GrokUsage> {
    let (pool, bot_items) = pool_reading(env, state, settings, tab);
    let grok = match snapshot_view(env, state, settings, ProviderId::Grok) {
        Some(SnapshotView::Grok(s)) => s,
        _ => None,
    };
    let cursor = match snapshot_view(env, state, settings, ProviderId::Cursor) {
        Some(SnapshotView::Cursor(s)) => s,
        _ => None,
    };
    let grok_loaded = grok.is_some();
    let (chat_products, saved_resets, shares) = grok
        .map(|s| (s.breakdown_products, s.saved_resets, s.pool_shares))
        .unwrap_or_default();
    build_pool_tab(
        &PoolTabInput {
            tab,
            name: settings.provider_name(tab),
            status: status(env, settings.headline_source(tab)),
            pool,
            grok_signed_in: env.sessions.signed_in(ProviderId::Grok),
            grok_error: status(env, ProviderId::Grok).last_error,
            grok_loaded,
            chat_products,
            saved_resets,
            shares,
            bot_items,
            build_cost: cursor.as_ref().and_then(|c| c.cost.clone()),
            total_cost: cursor.and_then(|c| c.pool_cost),
        },
        ctx,
    )
}

/// The Grok Build tab of a shared pool.
fn pool_build(
    env: &ViewEnv<'_>,
    state: &PanelState,
    settings: &Settings,
    ctx: &PanelContext,
) -> PanelVm<CursorUsage> {
    let tab = ProviderId::Cursor;
    let cursor = match snapshot_view(env, state, settings, tab) {
        Some(SnapshotView::Cursor(s)) => s,
        _ => None,
    };
    build_pool_build(
        &PoolBuildInput {
            name: settings.provider_name(tab),
            status: status(env, tab),
            pool: pool_reading(env, state, settings, tab).0,
            cost: cursor.and_then(|c| c.cost),
        },
        ctx,
    )
}

/// One Overview card input per visible provider, in the user's order.
pub fn card_inputs(
    model: &AppModel,
    sessions: &Sessions,
    openrouter: Option<(Option<f64>, bool, Option<f64>)>,
) -> Vec<OverviewCardInput> {
    let settings = model.settings().snapshot();
    // One pool, one card: the combined Grok tab's stands for the others.
    let combined = settings.shared_pool && settings.is_provider_enabled(ProviderId::GrokAll);
    settings
        .visible_usage_providers()
        .into_iter()
        .filter(|p| !combined || *p == ProviderId::GrokAll || !p.is_in_shared_pool())
        .filter_map(|p| {
            let source = settings.headline_source(p);
            let poller = &model.registry().entry(source)?.poller;
            let percent = poller.overview_used_percent();
            let state = sessions.signed_in(source);
            let facts = openrouter.filter(|_| p == ProviderId::OpenRouter);
            let (key_usage_usd, has_budget_source, remaining_usd) =
                facts.unwrap_or((None, false, None));
            Some(OverviewCardInput {
                provider: p,
                // An OpenRouter key without a credit limit has a snapshot but no
                // percent; its card shows the spend, not "No OpenRouter data yet".
                has_snapshot: percent.is_some() || facts.is_some(),
                percent,
                reset_at: poller.overview_resets_at(),
                signed_in: state,
                needs_sign_in: !state,
                key_usage_usd,
                has_budget_source,
                remaining_usd,
                detail: CardDetail::Single,
                shared_pool: settings.shared_pool,
            })
        })
        .collect()
}

fn openrouter_card_facts(
    env: &ViewEnv<'_>,
    state: &PanelState,
    settings: &Settings,
) -> Option<(Option<f64>, bool, Option<f64>)> {
    match snapshot_view(env, state, settings, ProviderId::OpenRouter)? {
        SnapshotView::OpenRouter(Some(s)) => Some((
            Some(s.key_usage_usd),
            s.budget_source.is_some(),
            s.remaining_usd,
        )),
        _ => None,
    }
}

/// The Overview panel's view model.
pub fn overview(env: &ViewEnv<'_>, state: &PanelState) -> OverviewPanelVm {
    let settings = env.model.settings().snapshot();
    let calendar = Calendar::local(env.clock);
    let today = calendar.date_of(env.now);
    let live = today_series(
        env.model.registry(),
        &settings,
        env.sessions,
        &calendar,
        today,
    );
    let daily = env
        .overview
        .daily_input(state.offset(ProviderId::Overview), &live, today);
    let mut cards = card_inputs(
        env.model,
        env.sessions,
        openrouter_card_facts(env, state, &settings),
    );
    let mut spend = Vec::new();
    let mut resets = Vec::new();
    let insight_of = |p| {
        let source = env.model.registry().insight(p)?;
        Some(source(env.now, env.clock))
    };
    let pooled = |p: ProviderId| settings.shared_pool && p.is_in_shared_pool();
    // A shared pool resets once and is reported once, whichever of its cards
    // are on.
    if cards.iter().any(|c| pooled(c.provider))
        && let Some(pool) = insight_of(ProviderId::GrokAll)
    {
        resets.extend(pool.resets);
        if let Some(card) = cards.iter_mut().find(|c| c.provider == ProviderId::GrokAll) {
            card.detail = pool.detail;
            spend.extend(pool.spend);
        } else if cards.iter().any(|c| c.provider == ProviderId::Cursor) {
            spend.extend(insight_of(ProviderId::Cursor).and_then(|i| i.spend));
        }
    }
    for card in cards.iter_mut().filter(|c| !pooled(c.provider)) {
        let Some(insight) = insight_of(card.provider) else {
            continue;
        };
        card.detail = insight.detail;
        spend.extend(insight.spend);
        resets.extend(insight.resets);
    }
    build_overview(
        &OverviewInput {
            version: Some(env.version.to_owned()),
            cards,
            daily,
            spend,
            resets,
        },
        &PanelContext {
            now: env.now,
            calendar,
        },
    )
}

/// Builds the panel for `provider` (Overview included).
pub fn build_view(env: &ViewEnv<'_>, state: &PanelState, provider: ProviderId) -> PanelView {
    let settings = env.model.settings().snapshot();
    let ctx = PanelContext {
        now: env.now,
        calendar: Calendar::local(env.clock),
    };
    if settings.shared_pool {
        match provider {
            ProviderId::GrokAll | ProviderId::Grok => {
                return PanelView::Grok(pool_tab(env, state, &settings, provider, &ctx));
            }
            ProviderId::Cursor => {
                return PanelView::Cursor(pool_build(env, state, &settings, &ctx));
            }
            _ => {}
        }
    }
    let status = status(env, provider);
    let view = snapshot_view(env, state, &settings, provider);
    match (provider, view) {
        (ProviderId::Overview, _) => PanelView::Overview(overview(env, state)),
        (ProviderId::Grok | ProviderId::GrokAll, v) => PanelView::Grok(build_grok(
            &GrokInput {
                status,
                is_signed_in: env.sessions.auth_state(provider).is_signed_in,
                snapshot: v.and_then(|v| match v {
                    SnapshotView::Grok(s) => s,
                    _ => None,
                }),
            },
            &ctx,
        )),
        (ProviderId::Grokbot, v) => {
            let mut panel = build_grokbot(
                &GrokbotInput {
                    status,
                    snapshot: v.and_then(|v| match v {
                        SnapshotView::Grokbot(s) => s,
                        _ => None,
                    }),
                },
                &ctx,
            );
            if settings.shared_pool {
                settings
                    .provider_name(provider)
                    .clone_into(&mut panel.header.title);
            }
            PanelView::Grokbot(panel)
        }
        (ProviderId::Cursor, v) => PanelView::Cursor(build_cursor(
            &CursorInput {
                status,
                snapshot: v.and_then(|v| match v {
                    SnapshotView::Cursor(s) => s,
                    _ => None,
                }),
            },
            &ctx,
        )),
        (ProviderId::Claude, v) => {
            let (snapshot, code) = match v {
                Some(SnapshotView::Claude(s, c)) => (s, c),
                _ => (None, None),
            };
            PanelView::Claude(build_claude(
                &ClaudeInput {
                    status,
                    snapshot,
                    code,
                },
                &ctx,
            ))
        }
        (ProviderId::ChatGpt, v) => PanelView::ChatGpt(build_chatgpt(
            &ChatGptInput {
                status,
                snapshot: v.and_then(|v| match v {
                    SnapshotView::ChatGpt(s) => s,
                    _ => None,
                }),
            },
            &ctx,
        )),
        (ProviderId::OpenCode, v) => PanelView::OpenCode(build_opencode(
            &OpenCodeInput {
                status,
                snapshot: v.and_then(|v| match v {
                    SnapshotView::OpenCode(s) => s,
                    _ => None,
                }),
            },
            &ctx,
        )),
        (ProviderId::Gemini, v) => PanelView::Gemini(build_gemini(
            &GeminiInput {
                status,
                snapshot: v.and_then(|v| match v {
                    SnapshotView::Gemini(s) => s,
                    _ => None,
                }),
            },
            &ctx,
        )),
        (ProviderId::OpenRouter, v) => PanelView::OpenRouter(build_openrouter(
            &OpenRouterInput {
                status,
                snapshot: v.and_then(|v| match v {
                    SnapshotView::OpenRouter(s) => s,
                    _ => None,
                }),
                key_draft: state.key_draft.clone(),
                is_replacing: state.replacing_key,
                auth_error: state
                    .key_error
                    .clone()
                    .or_else(|| env.sessions.auth_state(provider).last_auth_error),
            },
            &ctx,
        )),
    }
}
