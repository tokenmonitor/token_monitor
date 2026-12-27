//! The MCP report built from the app's panel snapshots, pollers and settings.

use std::sync::Arc;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use tokenmon_app::mcp::{
    AppReportSource, QuotaView, RefreshState, chatgpt_quota, history_from_days, problem_kind,
    provider_report, view_days, view_quota,
};
use tokenmon_app::registry::{ProviderEntry, ProviderRegistry, SessionKey};
use tokenmon_app::sources::SnapshotView;
use tokenmon_app::testing::FakePoller;
use tokenmon_core::settings::{AppSettings, SettingsFile};
use tokenmon_core::usage::source::UsageSource;
use tokenmon_core::{FixedClock, ProviderError, ProviderErrorContext, ProviderId, UsageError};
use tokenmon_mcp::handler::ReportSource;
use tokenmon_mcp::report::{AmountUnit, DataState, ProblemKind, QuotaWindow, WindowKind};
use tokenmon_provider_chatgpt::{ChatGptSnapshot, UsageWindow};
use tokenmon_ui::panels::claude_chatgpt::{ChatGptSnapshotInput, ClaudeSnapshotInput, WindowInput};
use tokenmon_ui::panels::common::{
    AllowanceNoun, DailyBudgetInput, DayInput, FooterKind, TokensInput, WeekArrows,
};
use tokenmon_ui::panels::gemini::{GeminiGroupInput, GeminiSnapshotInput, GeminiWindowInput};
use tokenmon_ui::panels::grok::GrokSnapshotInput;
use tokenmon_ui::panels::grokbot_cursor::{
    CursorPoolInput, CursorSnapshotInput, GrokbotSnapshotInput,
};
use tokenmon_ui::panels::opencode_openrouter::{
    BudgetSource, OpenCodeSnapshotInput, OpenCodeWindowInput, OpenCodeWindowKind,
    OpenRouterSnapshotInput,
};

fn at(hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 14, hour, 0, 0)
        .single()
        .expect("valid instant")
}

fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, day).expect("valid date")
}

fn win(kind: WindowKind, used: f64, resets: Option<DateTime<Utc>>) -> QuotaWindow {
    QuotaWindow::new(kind, used).resetting_at(resets)
}

fn tokens(total: u64, cost: f64, models: &[(&str, u64)]) -> TokensInput {
    TokensInput {
        source: UsageSource::Account,
        total,
        input: total,
        output: 0,
        cache_read: 0,
        cache_write: 0,
        cost_usd: cost,
        has_unpriced: false,
        models: models.iter().map(|(m, n)| ((*m).to_owned(), *n)).collect(),
    }
}

fn day(d: u32, spent: f64, t: Option<TokensInput>) -> DayInput {
    DayInput {
        date: date(d),
        spent,
        budget: 14.0,
        is_prior_window: false,
        is_over_budget: false,
        tokens: t,
    }
}

fn daily(days: Vec<DayInput>) -> DailyBudgetInput {
    DailyBudgetInput {
        days,
        later_days: 0,
        accent: ProviderId::Claude.panel_accent(),
        noun: AllowanceNoun::Weekly,
        pace: None,
        footer_kind: FooterKind::Generic,
        show_live_footer: true,
        arrows: Some(WeekArrows {
            previous: true,
            next: false,
        }),
        fill_threshold: 0.005,
    }
}

fn claude(five: Option<f64>, week: Option<f64>, bars: Option<DailyBudgetInput>) -> SnapshotView {
    let w = |used, resets| WindowInput {
        label: None,
        used_percent: used,
        resets_at: resets,
    };
    SnapshotView::Claude(
        Some(ClaudeSnapshotInput {
            pool_name: "Max".to_owned(),
            five_hour: Some(w(five, Some(at(15)))),
            seven_day: Some(w(week, None)),
            weekly_label: String::new(),
            weekly_resets_at: Some(at(23)),
            daily: bars,
            saved_resets: None,
        }),
        None,
    )
}

/// Claude's five-hour and weekly windows map to their kinds; the weekly reset
/// falls back to the panel's weekly reset, and a window without a percentage
/// is left out.
#[test]
fn claude_windows_map_with_fallback_reset() {
    let q = view_quota(&claude(Some(30.0), Some(60.0), None));
    assert_eq!(q.plan.as_deref(), Some("Max"));
    assert_eq!(
        q.windows,
        [
            win(WindowKind::FiveHour, 30.0, Some(at(15))),
            win(WindowKind::Weekly, 60.0, Some(at(23)))
        ]
    );
    assert_eq!(view_quota(&claude(None, Some(60.0), None)).windows.len(), 1);
}

/// Grok and Grokbot report one weekly window; an empty pool name is no plan.
#[test]
fn grok_and_grokbot_are_weekly() {
    let grok = SnapshotView::Grok(Some(GrokSnapshotInput {
        pool_shares: None,
        used_percent: 12.0,
        resets_at: Some(at(20)),
        breakdown_products: vec![],
        week: None,
        saved_resets: None,
    }));
    assert_eq!(
        view_quota(&grok),
        QuotaView {
            plan: None,
            windows: vec![win(WindowKind::Weekly, 12.0, Some(at(20)))]
        }
    );
    let grokbot = SnapshotView::Grokbot(Some(GrokbotSnapshotInput {
        pool_name: "  ".to_owned(),
        used_percent: 101.0,
        has_included_allowance: true,
        resets_at: None,
        breakdown: None,
        daily: None,
    }));
    let q = view_quota(&grokbot);
    assert_eq!(q.plan, None);
    assert!(q.windows[0].limit_reached);
}

/// Cursor pools are monthly; with several pools each is named, a pool without
/// its own reset uses the plan's.
#[test]
fn cursor_pools_are_named_when_several() {
    let pool = |label: &str, used, resets| CursorPoolInput {
        label: label.to_owned(),
        used_percent: used,
        resets_at: resets,
    };
    let input = |pools| {
        SnapshotView::Cursor(Some(CursorSnapshotInput {
            pool_cost: None,
            plan_name: "Pro".to_owned(),
            pools,
            resets_at: Some(at(22)),
            daily: None,
            cost: None,
        }))
    };
    let one = view_quota(&input(vec![pool("Included", 40.0, None)]));
    assert_eq!(one.plan.as_deref(), Some("Pro"));
    assert_eq!(one.windows, [win(WindowKind::Monthly, 40.0, Some(at(22)))]);
    let two = view_quota(&input(vec![
        pool("Auto", 10.0, Some(at(21))),
        pool("API", 70.0, None),
    ]));
    assert_eq!(
        two.windows[0],
        win(WindowKind::Monthly, 10.0, Some(at(21))).in_pool("Auto")
    );
    assert_eq!(two.windows[1].pool.as_deref(), Some("API"));
}

/// OpenCode windows keep their own kinds.
#[test]
fn opencode_windows_keep_their_kinds() {
    let w = |kind, used| OpenCodeWindowInput {
        kind,
        used_percent: used,
        resets_at: None,
    };
    let view = SnapshotView::OpenCode(Some(OpenCodeSnapshotInput {
        pool_name: "Go".to_owned(),
        windows: vec![
            w(OpenCodeWindowKind::FiveHour, 1.0),
            w(OpenCodeWindowKind::Weekly, 2.0),
            w(OpenCodeWindowKind::Monthly, 3.0),
        ],
        is_estimated: false,
        daily: None,
        models: vec![],
        show_all_models: false,
        models_expanded: false,
        local_stats: None,
    }));
    let kinds: Vec<_> = view_quota(&view).windows.iter().map(|w| w.kind).collect();
    assert_eq!(
        kinds,
        [
            WindowKind::FiveHour,
            WindowKind::Weekly,
            WindowKind::Monthly
        ]
    );
}

fn openrouter(used: Option<f64>, budget: Option<f64>) -> SnapshotView {
    SnapshotView::OpenRouter(Some(OpenRouterSnapshotInput {
        budget_source: Some(BudgetSource::KeyLimit),
        budget_usd: budget,
        used_percent: used,
        used_usd: 2.5,
        remaining_usd: None,
        resets_at: Some(at(23)),
        account_used_usd: None,
        key_usage_usd: 0.0,
        key_usage_daily_usd: 0.0,
        models: vec![],
        show_all_models: false,
        daily: None,
    }))
}

/// OpenRouter is a credits window with dollar amounts when it has a budget,
/// and no window without a percentage.
#[test]
fn openrouter_is_credits_with_amounts() {
    let q = view_quota(&openrouter(Some(25.0), Some(10.0)));
    let w = &q.windows[0];
    assert_eq!(
        (w.kind, w.used_percent, w.resets_at),
        (WindowKind::Credits, 25.0, Some(at(23)))
    );
    let amount = w.amount.expect("amounts");
    assert_eq!(
        (amount.used, amount.limit, amount.unit),
        (2.5, 10.0, AmountUnit::Usd)
    );
    assert_eq!(
        view_quota(&openrouter(Some(25.0), None)).windows[0].amount,
        None
    );
    assert_eq!(view_quota(&openrouter(None, Some(10.0))).windows, []);
}

/// Gemini groups become pools with their five-hour and weekly windows.
#[test]
fn gemini_groups_are_pools() {
    let w = |used| {
        Some(GeminiWindowInput {
            used_percent: used,
            resets_at: None,
        })
    };
    let view = SnapshotView::Gemini(Some(GeminiSnapshotInput {
        groups: vec![
            GeminiGroupInput {
                name: "Gemini Models".to_owned(),
                description: None,
                five_hour: w(26.0),
                weekly: w(8.0),
                untouched: false,
                daily: None,
            },
            GeminiGroupInput {
                name: "Claude and GPT models".to_owned(),
                description: None,
                five_hour: None,
                weekly: w(0.0),
                untouched: true,
                daily: None,
            },
        ],
    }));
    let q = view_quota(&view);
    let got: Vec<_> = q
        .windows
        .iter()
        .map(|w| (w.pool.as_deref(), w.kind, w.used_percent))
        .collect();
    assert_eq!(
        got,
        [
            (Some("Gemini Models"), WindowKind::FiveHour, 26.0),
            (Some("Gemini Models"), WindowKind::Weekly, 8.0),
            (Some("Claude and GPT models"), WindowKind::Weekly, 0.0),
        ]
    );
}

/// An empty snapshot and ChatGPT's panel view yield no windows.
#[test]
fn empty_views_have_no_windows() {
    for view in [
        SnapshotView::Grok(None),
        SnapshotView::Claude(None, None),
        SnapshotView::Gemini(None),
        SnapshotView::ChatGpt(None),
    ] {
        assert_eq!(view_quota(&view), QuotaView::default());
    }
}

fn cg(seconds: Option<i64>, used: f64) -> UsageWindow {
    UsageWindow {
        used_percent: used,
        resets_at: Some(at(18)),
        window_seconds: seconds,
    }
}

fn chatgpt(
    primary: Option<UsageWindow>,
    secondary: Option<UsageWindow>,
    limit: bool,
    allowed: bool,
) -> ChatGptSnapshot {
    ChatGptSnapshot {
        fetched_at: at(12),
        plan_name: Some("plus".to_owned()),
        allowed,
        limit_reached: limit,
        primary,
        secondary,
        saved_resets: None,
    }
}

/// ChatGPT windows are classified by length; unknown lengths are left out
/// rather than guessed.
#[test]
fn chatgpt_windows_classify_by_length() {
    let q = chatgpt_quota(&chatgpt(
        Some(cg(Some(18_000), 40.0)),
        Some(cg(Some(604_800), 20.0)),
        false,
        true,
    ));
    assert_eq!(q.plan.as_deref(), Some("plus"));
    let kinds: Vec<_> = q
        .windows
        .iter()
        .map(|w| (w.kind, w.limit_reached))
        .collect();
    assert_eq!(
        kinds,
        [(WindowKind::FiveHour, false), (WindowKind::Weekly, false)]
    );
    let more = chatgpt_quota(&chatgpt(
        Some(cg(Some(86_400), 1.0)),
        Some(cg(Some(30 * 86_400), 1.0)),
        false,
        true,
    ));
    let kinds: Vec<_> = more.windows.iter().map(|w| w.kind).collect();
    assert_eq!(kinds, [WindowKind::Daily, WindowKind::Monthly]);
    let unknown = chatgpt_quota(&chatgpt(
        Some(cg(None, 1.0)),
        Some(cg(Some(7_200), 1.0)),
        false,
        true,
    ));
    assert_eq!(unknown.windows, []);
}

/// ChatGPT's limit-reached and not-allowed flags mark every window.
#[test]
fn chatgpt_flags_block_every_window() {
    for (limit, allowed) in [(true, true), (false, false)] {
        let q = chatgpt_quota(&chatgpt(Some(cg(Some(18_000), 10.0)), None, limit, allowed));
        assert!(q.windows.iter().all(|w| w.limit_reached));
    }
}

/// Each refresh error maps to its problem kind; a cancelled refresh is no
/// problem.
#[test]
fn errors_map_to_problem_kinds() {
    let c = ProviderErrorContext::Claude;
    let custom = |usage| ProviderError::Custom {
        message: "x".to_owned(),
        usage,
    };
    for (e, k) in [
        (
            ProviderError::NotSignedIn(c),
            Some(ProblemKind::NotSignedIn),
        ),
        (
            ProviderError::Unauthorized(c),
            Some(ProblemKind::Unauthorized),
        ),
        (
            ProviderError::BadResponse(c, "b".into()),
            Some(ProblemKind::BadResponse),
        ),
        (
            ProviderError::Network(c, "n".into()),
            Some(ProblemKind::Network),
        ),
        (ProviderError::Cancelled, None),
        (
            custom(UsageError::RateLimited { retry_after: None }),
            Some(ProblemKind::RateLimited),
        ),
        (
            custom(UsageError::NotSignedIn),
            Some(ProblemKind::NotSignedIn),
        ),
        (
            custom(UsageError::Unauthorized),
            Some(ProblemKind::Unauthorized),
        ),
        (
            custom(UsageError::Network("n".into())),
            Some(ProblemKind::Network),
        ),
        (
            custom(UsageError::BadResponse("b".into())),
            Some(ProblemKind::BadResponse),
        ),
    ] {
        assert_eq!(problem_kind(&e), k, "{e:?}");
    }
}

/// Data state, problem and signed-in follow the windows and the last error.
#[test]
fn reports_follow_windows_and_errors() {
    let some = QuotaView {
        plan: Some("Max".into()),
        windows: vec![win(WindowKind::Weekly, 5.0, None)],
    };
    let ok = RefreshState {
        last_refreshed_at: Some(at(11)),
        last_error: None,
    };
    let r = provider_report(ProviderId::Claude, true, some.clone(), &ok);
    assert_eq!(
        (r.data_state, r.problem, r.signed_in),
        (DataState::Fresh, None, Some(true))
    );
    assert_eq!(
        (r.last_refreshed_at, r.plan.as_deref(), r.name.as_str()),
        (Some(at(11)), Some("Max"), "Claude")
    );

    let net = RefreshState {
        last_error: Some(ProviderError::Network(
            ProviderErrorContext::Claude,
            "x".into(),
        )),
        ..ok.clone()
    };
    let r = provider_report(ProviderId::Claude, true, some.clone(), &net);
    assert_eq!(
        (r.data_state, r.problem, r.signed_in),
        (DataState::Stale, Some(ProblemKind::Network), Some(true))
    );

    let out = RefreshState {
        last_error: Some(ProviderError::NotSignedIn(ProviderErrorContext::Claude)),
        ..ok.clone()
    };
    let r = provider_report(ProviderId::Claude, false, QuotaView::default(), &out);
    assert_eq!(
        (r.data_state, r.signed_in, r.enabled),
        (DataState::None, Some(false), false)
    );

    let r = provider_report(
        ProviderId::Claude,
        true,
        QuotaView::default(),
        &RefreshState::default(),
    );
    assert_eq!((r.data_state, r.signed_in), (DataState::None, None));

    let cancelled = RefreshState {
        last_error: Some(ProviderError::Cancelled),
        ..ok
    };
    assert_eq!(
        provider_report(ProviderId::Claude, true, some, &cancelled).data_state,
        DataState::Fresh
    );
}

/// Daily bars are read from each provider's chart, and none from a snapshot
/// without one.
#[test]
fn view_days_reads_the_chart() {
    let bars = daily(vec![day(13, 4.0, None)]);
    assert_eq!(
        view_days(&claude(Some(1.0), Some(1.0), Some(bars))).len(),
        1
    );
    assert_eq!(view_days(&claude(Some(1.0), Some(1.0), None)), []);
    assert_eq!(view_days(&SnapshotView::Gemini(None)), []);
}

/// History keeps the last N days up to today, oldest first, one per date,
/// with tokens, cost, and models summed and sorted by tokens.
#[test]
fn history_keeps_recent_days_and_sums_models() {
    let bars = vec![
        day(
            14,
            9.0,
            Some(tokens(300, 0.5, &[("opus", 200), ("haiku", 100)])),
        ),
        day(15, 1.0, None), // tomorrow: dropped
        day(10, 2.0, None), // too old for 3 days: dropped
        day(12, 3.0, Some(tokens(50, 0.0, &[("haiku", 150)]))),
        day(12, 99.0, None), // duplicate date from an older week: first wins
        day(13, 4.0, None),
    ];
    let h = history_from_days(ProviderId::Claude, &bars, date(14), 3);
    let got: Vec<_> = h
        .days
        .iter()
        .map(|d| (d.date, d.used_percent, d.tokens, d.cost_usd))
        .collect();
    assert_eq!(
        got,
        [
            (date(12), Some(3.0), Some(50), None),
            (date(13), Some(4.0), None, None),
            (date(14), Some(9.0), Some(300), Some(0.5)),
        ]
    );
    let models: Vec<_> = h
        .models
        .iter()
        .map(|m| (m.model.as_str(), m.tokens))
        .collect();
    assert_eq!(models, [("haiku", Some(250)), ("opus", Some(200))]);
    assert_eq!(
        history_from_days(ProviderId::Claude, &bars, date(14), 1)
            .days
            .len(),
        1
    );
}

fn source(views: Vec<(ProviderId, SnapshotView)>) -> AppReportSource {
    let entries = views
        .iter()
        .map(|(p, _)| {
            let poller = FakePoller::new(*p);
            ProviderEntry {
                provider: *p,
                session: SessionKey::of(&poller),
                poller,
            }
        })
        .collect();
    let registry = views
        .into_iter()
        .fold(ProviderRegistry::new(entries), |r, (p, v)| {
            r.with_view(p, Arc::new(move |_| v.clone()))
        });
    let settings = Arc::new(AppSettings::new(Arc::new(SettingsFile::in_memory())));
    AppReportSource::new(registry, settings, Arc::new(FixedClock::new(at(12))))
}

/// The app source reports every registered provider in registry order, with
/// the clock's time and the enabled setting.
#[test]
fn the_app_source_reports_every_registered_provider() {
    let src = source(vec![
        (ProviderId::Claude, claude(Some(30.0), Some(60.0), None)),
        (ProviderId::Gemini, SnapshotView::Gemini(None)),
    ]);
    let report = src.quota();
    assert_eq!(report.generated_at, at(12));
    let got: Vec<_> = report
        .providers
        .iter()
        .map(|p| (p.provider, p.data_state, p.windows.len()))
        .collect();
    assert_eq!(
        got,
        [
            (ProviderId::Claude, DataState::Fresh, 2),
            (ProviderId::Gemini, DataState::None, 0)
        ]
    );
    assert!(report.providers[0].enabled);
}

/// A provider registered without a view reports no data, and a quota source
/// override replaces the view's windows.
#[test]
fn quota_overrides_replace_views() {
    let poller = FakePoller::new(ProviderId::ChatGpt);
    let registry = ProviderRegistry::new(vec![ProviderEntry {
        provider: ProviderId::ChatGpt,
        session: SessionKey::of(&poller),
        poller,
    }]);
    let settings = Arc::new(AppSettings::new(Arc::new(SettingsFile::in_memory())));
    let clock = Arc::new(FixedClock::new(at(12)));
    let plain = AppReportSource::new(registry.clone(), Arc::clone(&settings), clock.clone());
    assert_eq!(plain.quota().providers[0].data_state, DataState::None);
    let over = AppReportSource::new(registry, settings, clock).with_quota(
        ProviderId::ChatGpt,
        Arc::new(|_| QuotaView {
            plan: None,
            windows: vec![win(WindowKind::Weekly, 1.0, None)],
        }),
    );
    assert_eq!(over.quota().providers[0].windows.len(), 1);
}

/// History reads the provider's chart; a provider without a view or bars has
/// none.
#[test]
fn the_app_source_reads_history_from_charts() {
    let bars = daily(vec![day(13, 4.0, None), day(14, 2.0, None)]);
    let src = source(vec![
        (ProviderId::Claude, claude(Some(1.0), Some(1.0), Some(bars))),
        (ProviderId::Gemini, SnapshotView::Gemini(None)),
    ]);
    let h = src.history(ProviderId::Claude, 7).expect("Claude has bars");
    assert_eq!(h.days.len(), 2);
    assert!(src.history(ProviderId::Gemini, 7).is_none());
    assert!(src.history(ProviderId::Grok, 7).is_none());
}

/// Every provider with a chart contributes its bars.
#[test]
fn view_days_reads_every_providers_chart() {
    let b = || Some(daily(vec![day(14, 1.0, None)]));
    let views = [
        SnapshotView::Grok(Some(GrokSnapshotInput {
            pool_shares: None,
            used_percent: 1.0,
            resets_at: None,
            breakdown_products: vec![],
            week: b(),
            saved_resets: None,
        })),
        SnapshotView::Grokbot(Some(GrokbotSnapshotInput {
            pool_name: String::new(),
            used_percent: 1.0,
            has_included_allowance: true,
            resets_at: None,
            breakdown: None,
            daily: b(),
        })),
        SnapshotView::Cursor(Some(CursorSnapshotInput {
            pool_cost: None,
            plan_name: String::new(),
            pools: vec![],
            resets_at: None,
            daily: b(),
            cost: None,
        })),
        SnapshotView::ChatGpt(Some(ChatGptSnapshotInput {
            plan_name: String::new(),
            pool_name: String::new(),
            primary: None,
            secondary: None,
            limit_reached: false,
            allowed: true,
            saved_resets: None,
            daily: b(),
        })),
        SnapshotView::OpenCode(Some(OpenCodeSnapshotInput {
            pool_name: String::new(),
            windows: vec![],
            is_estimated: false,
            daily: b(),
            models: vec![],
            show_all_models: false,
            models_expanded: false,
            local_stats: None,
        })),
        match openrouter(None, None) {
            SnapshotView::OpenRouter(Some(o)) => {
                SnapshotView::OpenRouter(Some(OpenRouterSnapshotInput { daily: b(), ..o }))
            }
            _ => unreachable!("openrouter() builds an OpenRouter view"),
        },
    ];
    for v in &views {
        assert_eq!(view_days(v).len(), 1, "{v:?}");
    }
}
