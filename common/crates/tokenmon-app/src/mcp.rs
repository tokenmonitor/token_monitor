//! The MCP server's view of the app: builds the [`QuotaReport`] and history
//! from the registry, the settings and each provider's quota source.
//!
//! Each provider contributes a [`QuotaSource`]: most read their panel
//! snapshot ([`view_quota`]), ChatGPT reads its typed snapshot because only
//! that carries each window's length ([`chatgpt_quota`]). The poller supplies
//! freshness and the last error; the settings say whether the provider is on.
//! Nothing here reads a credential: the report types have no field for one.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, Days, NaiveDate, Utc};
use tokenmon_core::net::ProviderError;
use tokenmon_core::settings::AppSettings;
use tokenmon_core::{Clock, ProviderId, UsageError};
use tokenmon_mcp::handler::ReportSource;
use tokenmon_mcp::report::{
    AmountUnit, DataState, HistoryDay, ModelUsage, ProblemKind, ProviderHistory, ProviderReport,
    QuotaReport, QuotaWindow, WindowAmount, WindowKind,
};
use tokenmon_provider_chatgpt::{ChatGptPoller, ChatGptSnapshot, UsageWindow};
use tokenmon_ui::panels::common::DayInput;
use tokenmon_ui::panels::opencode_openrouter::OpenCodeWindowKind;

use crate::registry::ProviderRegistry;
use crate::sources::{SnapshotView, ViewQuery, ViewSource};

/// Weeks of daily bars read for history: enough for the 30 days the tool
/// allows.
const HISTORY_WEEKS: i32 = 5;

/// A provider's plan and quota windows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct QuotaView {
    /// Plan or tier name, when known.
    pub plan: Option<String>,
    /// Every window the provider reports.
    pub windows: Vec<QuotaWindow>,
}

/// Reads a provider's current [`QuotaView`].
pub type QuotaSource = Arc<dyn Fn(&ViewQuery<'_>) -> QuotaView + Send + Sync>;

fn nonempty(s: &str) -> Option<String> {
    let t = s.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

fn window(kind: WindowKind, used: f64, resets_at: Option<DateTime<Utc>>) -> QuotaWindow {
    QuotaWindow::new(kind, used).resetting_at(resets_at)
}

fn opencode_kind(kind: OpenCodeWindowKind) -> WindowKind {
    match kind {
        OpenCodeWindowKind::FiveHour => WindowKind::FiveHour,
        OpenCodeWindowKind::Weekly => WindowKind::Weekly,
        OpenCodeWindowKind::Monthly => WindowKind::Monthly,
    }
}

/// The plan and windows a panel snapshot shows. ChatGPT's panel input has no
/// window lengths, so its view yields no windows; register
/// [`chatgpt_quota_source`] for it.
pub fn view_quota(view: &SnapshotView) -> QuotaView {
    match view {
        SnapshotView::Grok(Some(g)) => QuotaView {
            plan: None,
            windows: vec![window(WindowKind::Weekly, g.used_percent, g.resets_at)],
        },
        SnapshotView::Grokbot(Some(g)) => QuotaView {
            plan: nonempty(&g.pool_name),
            windows: vec![window(WindowKind::Weekly, g.used_percent, g.resets_at)],
        },
        SnapshotView::Cursor(Some(c)) => QuotaView {
            plan: nonempty(&c.plan_name),
            windows: c
                .pools
                .iter()
                .map(|p| {
                    let w = window(
                        WindowKind::Monthly,
                        p.used_percent,
                        p.resets_at.or(c.resets_at),
                    );
                    if c.pools.len() > 1 {
                        w.in_pool(p.label.clone())
                    } else {
                        w
                    }
                })
                .collect(),
        },
        SnapshotView::Claude(Some(c), _) => QuotaView {
            plan: nonempty(&c.pool_name),
            windows: [
                c.five_hour
                    .as_ref()
                    .map(|w| (WindowKind::FiveHour, w, w.resets_at)),
                c.seven_day
                    .as_ref()
                    .map(|w| (WindowKind::Weekly, w, w.resets_at.or(c.weekly_resets_at))),
            ]
            .into_iter()
            .flatten()
            .filter_map(|(kind, w, resets)| {
                let mut q = window(kind, w.used_percent?, resets);
                q.pool = w.label.as_deref().and_then(nonempty);
                Some(q)
            })
            .collect(),
        },
        SnapshotView::OpenCode(Some(o)) => QuotaView {
            plan: nonempty(&o.pool_name),
            windows: o
                .windows
                .iter()
                .map(|w| window(opencode_kind(w.kind), w.used_percent, w.resets_at))
                .collect(),
        },
        SnapshotView::OpenRouter(Some(o)) => QuotaView {
            plan: None,
            windows: o
                .used_percent
                .map(|used| {
                    let w = window(WindowKind::Credits, used, o.resets_at);
                    match o.budget_usd {
                        Some(limit) => w.with_amount(WindowAmount {
                            used: o.used_usd,
                            limit,
                            unit: AmountUnit::Usd,
                        }),
                        None => w,
                    }
                })
                .into_iter()
                .collect(),
        },
        SnapshotView::Gemini(Some(g)) => QuotaView {
            plan: None,
            windows: g
                .groups
                .iter()
                .flat_map(|group| {
                    [
                        group.five_hour.as_ref().map(|w| (WindowKind::FiveHour, w)),
                        group.weekly.as_ref().map(|w| (WindowKind::Weekly, w)),
                    ]
                    .into_iter()
                    .flatten()
                    .map(|(kind, w)| {
                        window(kind, w.used_percent, w.resets_at).in_pool(group.name.clone())
                    })
                })
                .collect(),
        },
        _ => QuotaView::default(),
    }
}

fn chatgpt_kind(w: &UsageWindow) -> Option<WindowKind> {
    match w.window_seconds? {
        s if s == ChatGptSnapshot::WEEK_SECONDS => Some(WindowKind::Weekly),
        86_400 => Some(WindowKind::Daily),
        18_000 => Some(WindowKind::FiveHour),
        s if s >= 28 * 86_400 => Some(WindowKind::Monthly),
        _ => None,
    }
}

/// ChatGPT's windows from its typed snapshot. A window whose length is not
/// one of the known cadences is left out rather than guessed; the
/// snapshot's limit-reached and not-allowed flags mark every window.
pub fn chatgpt_quota(snapshot: &ChatGptSnapshot) -> QuotaView {
    let blocked = snapshot.limit_reached || !snapshot.allowed;
    QuotaView {
        plan: snapshot.plan_name.as_deref().and_then(nonempty),
        windows: [snapshot.primary.as_ref(), snapshot.secondary.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(|w| {
                Some(
                    window(chatgpt_kind(w)?, w.used_percent, w.resets_at)
                        .with_limit_reached(blocked),
                )
            })
            .collect(),
    }
}

/// ChatGPT's quota source over its poller.
pub fn chatgpt_quota_source(poller: &Arc<ChatGptPoller>) -> QuotaSource {
    let poller = Arc::clone(poller);
    Arc::new(move |_| {
        poller
            .snapshot()
            .as_ref()
            .map(chatgpt_quota)
            .unwrap_or_default()
    })
}

/// A quota source over a provider's panel source.
pub fn view_quota_source(view: ViewSource) -> QuotaSource {
    Arc::new(move |q| view_quota(&view(q)))
}

/// The problem kind of a refresh error; `None` for a cancelled refresh,
/// which is not a failure.
pub fn problem_kind(error: &ProviderError) -> Option<ProblemKind> {
    match error {
        ProviderError::NotSignedIn(_) => Some(ProblemKind::NotSignedIn),
        ProviderError::Unauthorized(_) => Some(ProblemKind::Unauthorized),
        ProviderError::BadResponse(..) => Some(ProblemKind::BadResponse),
        ProviderError::Network(..) => Some(ProblemKind::Network),
        ProviderError::Custom { usage, .. } => Some(match usage {
            UsageError::NotSignedIn => ProblemKind::NotSignedIn,
            UsageError::Unauthorized => ProblemKind::Unauthorized,
            UsageError::Network(_) => ProblemKind::Network,
            UsageError::BadResponse(_) => ProblemKind::BadResponse,
            UsageError::RateLimited { .. } => ProblemKind::RateLimited,
        }),
        ProviderError::Cancelled => None,
    }
}

/// What the poller knows about its last refresh.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RefreshState {
    /// When the last refresh finished.
    pub last_refreshed_at: Option<DateTime<Utc>>,
    /// The last refresh error, cleared by a success.
    pub last_error: Option<ProviderError>,
}

/// A provider's report from its quota, refresh state and enabled setting.
pub fn provider_report(
    provider: ProviderId,
    enabled: bool,
    quota: QuotaView,
    state: &RefreshState,
) -> ProviderReport {
    let problem = state.last_error.as_ref().and_then(problem_kind);
    let has_data = !quota.windows.is_empty();
    let data_state = match (has_data, problem) {
        (false, _) => DataState::None,
        (true, Some(_)) => DataState::Stale,
        (true, None) => DataState::Fresh,
    };
    let signed_in = match problem {
        Some(ProblemKind::NotSignedIn | ProblemKind::Unauthorized) => Some(false),
        _ => has_data.then_some(true),
    };
    ProviderReport {
        enabled,
        signed_in,
        data_state,
        problem,
        last_refreshed_at: state.last_refreshed_at,
        plan: quota.plan,
        windows: quota.windows,
        ..ProviderReport::empty(provider)
    }
}

/// The daily bars of a panel snapshot, when it has a chart.
pub fn view_days(view: &SnapshotView) -> Vec<DayInput> {
    let daily = match view {
        SnapshotView::Grok(Some(i)) => i.week.as_ref(),
        SnapshotView::Grokbot(Some(i)) => i.daily.as_ref(),
        SnapshotView::Cursor(Some(i)) => i.daily.as_ref(),
        SnapshotView::Claude(Some(i), _) => i.daily.as_ref(),
        SnapshotView::ChatGpt(Some(i)) => i.daily.as_ref(),
        SnapshotView::OpenCode(Some(i)) => i.daily.as_ref(),
        SnapshotView::OpenRouter(Some(i)) => i.daily.as_ref(),
        _ => None,
    };
    daily.map(|d| d.days.clone()).unwrap_or_default()
}

/// History from daily bars: the last `days` dates up to `today`, oldest
/// first, one entry per date (the first bar seen wins), and per-model tokens
/// summed over those days, most tokens first.
pub fn history_from_days(
    provider: ProviderId,
    bars: &[DayInput],
    today: NaiveDate,
    days: u32,
) -> ProviderHistory {
    let first = today
        .checked_sub_days(Days::new(u64::from(days.saturating_sub(1))))
        .unwrap_or(NaiveDate::MIN);
    let by_date: BTreeMap<NaiveDate, &DayInput> = bars
        .iter()
        .filter(|d| (first..=today).contains(&d.date))
        .fold(BTreeMap::new(), |mut m, d| {
            m.entry(d.date).or_insert(d);
            m
        });
    let mut models: BTreeMap<&str, u64> = BTreeMap::new();
    for t in by_date.values().filter_map(|d| d.tokens.as_ref()) {
        for (name, n) in &t.models {
            let total = models.entry(name.as_str()).or_default();
            *total = total.saturating_add(*n);
        }
    }
    let mut models: Vec<ModelUsage> = models
        .into_iter()
        .map(|(model, tokens)| ModelUsage {
            model: model.to_owned(),
            tokens: Some(tokens),
            cost_usd: None,
            requests: None,
        })
        .collect();
    models.sort_by_key(|m| std::cmp::Reverse(m.tokens));
    ProviderHistory {
        provider,
        days: by_date
            .values()
            .map(|d| HistoryDay {
                date: d.date,
                used_percent: Some(d.spent),
                tokens: d.tokens.as_ref().map(|t| t.total),
                cost_usd: d.tokens.as_ref().map(|t| t.cost_usd).filter(|c| *c > 0.0),
            })
            .collect(),
        models,
    }
}

/// The app's [`ReportSource`]: the registry's pollers and views, the
/// settings, the clock and one [`QuotaSource`] per provider.
pub struct AppReportSource {
    registry: ProviderRegistry,
    settings: Arc<AppSettings>,
    clock: Arc<dyn Clock>,
    quotas: BTreeMap<ProviderId, QuotaSource>,
}

impl AppReportSource {
    /// A source over `registry`. Providers with a registered view read
    /// their quota from it; [`with_quota`](Self::with_quota) overrides one.
    pub fn new(
        registry: ProviderRegistry,
        settings: Arc<AppSettings>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let mut quotas: BTreeMap<_, _> = ProviderId::USAGE_PROVIDERS
            .into_iter()
            .filter_map(|p| Some((p, view_quota_source(registry.view(p)?.clone()))))
            .collect();
        if let Some(chatgpt) = &registry.chatgpt_quota {
            quotas.insert(ProviderId::ChatGpt, chatgpt.clone());
        }
        Self {
            registry,
            settings,
            clock,
            quotas,
        }
    }

    /// Uses `source` for `provider`'s quota.
    #[must_use]
    pub fn with_quota(mut self, provider: ProviderId, source: QuotaSource) -> Self {
        self.quotas.insert(provider, source);
        self
    }

    fn query(&self, week_offset: i32) -> ViewQuery<'_> {
        ViewQuery {
            now: self.clock.now(),
            clock: self.clock.as_ref(),
            week_offset,
            show_all_models: true,
            settings: self.settings.snapshot(),
        }
    }
}

impl ReportSource for AppReportSource {
    fn quota(&self) -> QuotaReport {
        let q = self.query(0);
        let providers = self
            .registry
            .entries()
            .iter()
            .map(|e| {
                let quota = self
                    .quotas
                    .get(&e.provider)
                    .map(|s| s(&q))
                    .unwrap_or_default();
                let state = RefreshState {
                    last_refreshed_at: e.poller.last_refreshed_at(),
                    last_error: e.poller.last_error(),
                };
                provider_report(
                    e.provider,
                    q.settings.is_provider_enabled(e.provider),
                    quota,
                    &state,
                )
            })
            .collect();
        QuotaReport {
            generated_at: q.now,
            providers,
        }
    }

    fn history(&self, provider: ProviderId, days: u32) -> Option<ProviderHistory> {
        if let Some(history) = self.registry.history().tokens() {
            let today = self.clock.now().date_naive();
            let rows: Vec<_> = history
                .rows()
                .into_iter()
                .filter(|r| {
                    r.provider == provider
                        && (0..i64::from(days)).contains(&(today - r.day).num_days())
                })
                .collect();
            if !rows.is_empty() {
                let report = tokenmon_core::storage::tokens::report(
                    &rows,
                    None,
                    tokenmon_core::storage::tokens::Period::Day,
                );
                return Some(ProviderHistory {
                    provider,
                    days: report
                        .trend
                        .into_iter()
                        .map(|(date, tokens)| HistoryDay {
                            date,
                            tokens: Some(tokens),
                            cost_usd: None,
                            used_percent: None,
                        })
                        .collect(),
                    models: report
                        .models
                        .into_iter()
                        .map(|(model, tokens)| ModelUsage {
                            model,
                            tokens: Some(tokens),
                            requests: None,
                            cost_usd: None,
                        })
                        .collect(),
                });
            }
        }
        let view = self.registry.view(provider)?;
        let bars: Vec<DayInput> = (0..HISTORY_WEEKS)
            .flat_map(|w| view_days(&view(&self.query(-w))))
            .collect();
        if bars.is_empty() {
            return None;
        }
        let today = self.clock.now_local().date_naive();
        Some(history_from_days(provider, &bars, today, days))
    }
}
