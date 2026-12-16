//! Daily-chart inputs: navigation state, over-budget flags, pace resolution
//! and Grok's per-product week.

use chrono::{DateTime, TimeZone, Utc};
use tokenmon_app::daily::{ChartContext, daily_input, grok_week_input, noun_for};
use tokenmon_core::ProviderId;
use tokenmon_core::usage::{Calendar, DailyBudgetDay, DailyTokenUsage, UsageSource};
use tokenmon_provider_grok::models::{DailyUsageDay, DailyUsageWeek};
use tokenmon_ui::panels::common::{AllowanceNoun, FooterKind};

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 7, 8, 12, 0, 0)
        .single()
        .expect("instant")
}

fn ctx<'a>(cal: &'a Calendar<'a>, offset: i32) -> ChartContext<'a> {
    ChartContext {
        provider: ProviderId::Claude,
        noun: AllowanceNoun::Weekly,
        period_used_percent: Some(30.0),
        period_start: None,
        resets_at: None,
        week_offset: offset,
        now: now(),
        calendar: cal,
    }
}

fn bars() -> Vec<DailyBudgetDay> {
    (0..7)
        .map(|i| {
            DailyBudgetDay::new(
                Utc.with_ymd_and_hms(2026, 7, 6 + i, 0, 0, 0)
                    .single()
                    .expect("instant"),
                if i == 0 { 40.0 } else { 1.0 },
                100.0 / 7.0,
            )
        })
        .collect()
}

fn week(days: usize, estimated: bool, has_data: bool) -> DailyUsageWeek {
    DailyUsageWeek {
        week_start: now(),
        week_end: now(),
        days: (0..days)
            .map(|i| DailyUsageDay {
                day_start: now() + chrono::Duration::days(i64::try_from(i).expect("small")),
                weekday_symbol: "Wed".into(),
                day_of_month: "8".into(),
                segments: Vec::new(),
                is_today: i == 0,
                is_after_reset: false,
            })
            .collect(),
        legend_products: Vec::new(),
        has_daily_data: has_data,
        is_estimated: estimated,
    }
}

/// No bars means no chart card.
#[test]
fn test_empty_bars_give_no_chart() {
    let cal = Calendar::utc();
    assert!(daily_input(&[], &ctx(&cal, 0)).is_none());
}

/// The current period shows the live footer and cannot go forward; the
/// over-budget flag follows spent versus allowance.
#[test]
fn test_current_period_navigation_and_over_budget() {
    let cal = Calendar::utc();
    let input = daily_input(&bars(), &ctx(&cal, 0)).expect("chart");
    assert!(input.show_live_footer);
    assert!(!input.can_go_next);
    assert!(input.has_navigation);
    assert!(input.days[0].is_over_budget);
    assert!(!input.days[1].is_over_budget);
    assert!(input.pace.is_some());
}

/// An earlier period drops pace and the live footer and allows forward.
#[test]
fn test_earlier_period_hides_live_footer() {
    let cal = Calendar::utc();
    let input = daily_input(&bars(), &ctx(&cal, -1)).expect("chart");
    assert!(!input.show_live_footer);
    assert!(input.can_go_next);
    assert!(input.pace.is_none());
}

/// Cursor and OpenCode say monthly; the rest weekly.
#[test]
fn test_noun_per_provider() {
    assert_eq!(noun_for(ProviderId::Cursor), AllowanceNoun::Monthly);
    assert_eq!(noun_for(ProviderId::OpenCode), AllowanceNoun::Monthly);
    assert_eq!(noun_for(ProviderId::Grok), AllowanceNoun::Weekly);
    assert_eq!(noun_for(ProviderId::Claude), AllowanceNoun::Weekly);
}

/// Token counts carry over with negatives floored at zero.
#[test]
fn test_tokens_carry_over() {
    let cal = Calendar::utc();
    let mut days = bars();
    days[0].tokens = Some(DailyTokenUsage {
        input_tokens: 10,
        output_tokens: -5,
        ..DailyTokenUsage::new(UsageSource::Account)
    });
    let input = daily_input(&days, &ctx(&cal, 0)).expect("chart");
    let t = input.days[0].tokens.as_ref().expect("tokens");
    assert_eq!((t.input, t.output), (10, 0));
}

/// Without a used percent there is nothing to pace.
#[test]
fn test_no_used_percent_means_no_pace() {
    let cal = Calendar::utc();
    let context = ChartContext {
        period_used_percent: None,
        ..ctx(&cal, 0)
    };
    assert!(
        daily_input(&bars(), &context)
            .expect("chart")
            .pace
            .is_none()
    );
}

/// A weekly pool whose bars are all prior-window has no pace start, hence no
/// pace.
#[test]
fn test_weekly_pool_with_only_prior_window_bars_has_no_pace() {
    let cal = Calendar::utc();
    let mut days = bars();
    for d in &mut days {
        d.is_prior_window = true;
    }
    assert!(
        daily_input(&days, &ctx(&cal, 0))
            .expect("chart")
            .pace
            .is_none()
    );
}

/// A monthly pool paces from its known cycle start.
#[test]
fn test_monthly_pool_paces_from_its_known_start() {
    let cal = Calendar::utc();
    let context = ChartContext {
        noun: AllowanceNoun::Monthly,
        period_start: Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).single(),
        resets_at: Utc.with_ymd_and_hms(2026, 8, 1, 0, 0, 0).single(),
        ..ctx(&cal, 0)
    };
    let input = daily_input(&bars(), &context).expect("chart");
    assert_eq!(input.noun, AllowanceNoun::Monthly);
    assert!(input.pace.is_some());
}

/// A monthly pool that cannot resolve its start shows no pace.
#[test]
fn test_monthly_pool_without_a_start_has_no_pace() {
    let cal = Calendar::utc();
    let context = ChartContext {
        noun: AllowanceNoun::Monthly,
        ..ctx(&cal, 0)
    };
    let mut days = bars();
    for d in &mut days {
        d.is_prior_window = true;
    }
    assert!(daily_input(&days, &context).expect("chart").pace.is_none());
}

/// Grok's week has no chart without days.
#[test]
fn test_grok_week_without_days_has_no_chart() {
    let cal = Calendar::utc();
    assert!(grok_week_input(&week(0, false, true), &ctx(&cal, 0)).is_none());
}

/// Grok's footer notes an estimate when the week is estimated or has no real
/// daily deltas, and not otherwise.
#[test]
fn test_grok_week_estimate_note_follows_the_week_flags() {
    let cal = Calendar::utc();
    let note = |estimated, has_data| {
        let input = grok_week_input(&week(7, estimated, has_data), &ctx(&cal, 0)).expect("chart");
        match input.footer_kind {
            FooterKind::GrokWeek { show_estimate_note } => show_estimate_note,
            other @ FooterKind::Generic => panic!("unexpected footer {other:?}"),
        }
    };
    assert!(note(true, true));
    assert!(note(false, false));
    assert!(!note(false, true));
}

/// Browsing an earlier Grok week hides pace and the live footer.
#[test]
fn test_grok_earlier_week_hides_pace() {
    let cal = Calendar::utc();
    let input = grok_week_input(&week(7, false, true), &ctx(&cal, -1)).expect("chart");
    assert!(input.pace.is_none());
    assert!(!input.show_live_footer);
    assert!(input.can_go_next);
}

/// Week arrows move exactly seven calendar days, regardless of reset weekday,
/// quota length, month boundaries or which renderer the provider uses.
#[test]
fn rolling_pages_align_across_providers() {
    use tokenmon_app::daily::rolling_input;
    use tokenmon_ui::panels::common::{PanelContext, build_daily_budget};
    let cal = Calendar::utc();
    let panel = PanelContext {
        now: now(),
        calendar: cal,
    };
    for provider in ProviderId::USAGE_PROVIDERS {
        if provider == ProviderId::Gemini {
            continue;
        }
        for width in [6_i64, 7, 8] {
            for offset in [0, -1, -2, -12] {
                let mut context = ctx(&cal, offset);
                context.provider = provider;
                context.noun = noun_for(provider);
                let chart = rolling_input(&context, |n| {
                    let base = now() + chrono::Duration::days(i64::from(n.get()) * width - 2);
                    if provider == ProviderId::Grok {
                        let mut w = week(usize::try_from(width).ok()?, false, true);
                        for (i, d) in w.days.iter_mut().enumerate() {
                            d.day_start = base + chrono::Duration::days(i64::try_from(i).ok()?);
                        }
                        return grok_week_input(&w, &context);
                    }
                    let days: Vec<_> = (0..width)
                        .map(|i| {
                            DailyBudgetDay::new(
                                base + chrono::Duration::days(i),
                                if n.get() == 0 { 1.0 } else { 5.0 },
                                14.3,
                            )
                        })
                        .collect();
                    daily_input(&days, &context)
                })
                .expect("provider period");
                let expected =
                    now().date_naive() + chrono::Duration::days(i64::from(offset) * 7 - 6);
                assert_eq!(chart.days.len(), 7, "{provider:?}, {offset}, {width}");
                for (date, day) in expected.iter_days().zip(&chart.days) {
                    assert_eq!(day.date, date);
                }
                let vm = build_daily_budget(&chart, &panel).expect("visible");
                assert_eq!(vm.bars.len(), 7);
                assert_eq!(
                    i64::try_from(vm.window_bars.len()).unwrap_or_default(),
                    width
                );
                assert_eq!(vm.window_bars[3].future, offset == 0);
                assert!(vm.bars.iter().all(|bar| !bar.future));
                assert_eq!(vm.can_go_next, offset < 0);
                if offset == 0 && provider != ProviderId::Grok {
                    assert_eq!(vm.range_label, "July 2 – 8");
                    assert_eq!(vm.bars[0].value_label, "5%");
                    assert_eq!(vm.bars[6].value_label, "1%");
                }
            }
        }
    }
}

/// A short live period keeps its own pace. Missing history must not become
/// zeros in the chart or synthetic entries in MCP history.
#[test]
fn rolling_week_after_reset_keeps_gaps_and_pace() {
    use tokenmon_app::daily::rolling_input;
    use tokenmon_ui::panels::common::{PanelContext, build_daily_budget};
    let cal = Calendar::utc();
    let context = ctx(&cal, 0);
    let live = daily_input(&[DailyBudgetDay::new(now(), 0.0, 14.3)], &context).expect("today");
    let chart = rolling_input(&context, |offset| match offset.get() {
        0 => Some(live.clone()),
        -1 => daily_input(
            &[DailyBudgetDay::new(
                now() - chrono::Duration::days(1),
                8.0,
                14.3,
            )],
            &context,
        ),
        _ => None,
    })
    .expect("page");
    assert_eq!(chart.days.len(), 2);
    assert_eq!(chart.pace, live.pace);
    assert!(chart.days[0].is_prior_window);
    let vm = build_daily_budget(
        &chart,
        &PanelContext {
            now: now(),
            calendar: cal,
        },
    )
    .expect("card");
    assert_eq!(vm.bars.len(), 7);
    assert_eq!(vm.bars[0].value_label, "—");
    assert!(vm.bars[0].hover.usage_line.is_none());
    assert_eq!(vm.bars[5].value_label, "8%");
    assert_eq!(vm.bars[6].value_label, "0%");
}

/// An unavailable adjacent window leaves empty dates instead of blocking the live panel.
#[test]
fn missing_previous_window_preserves_live_values() {
    let cal = Calendar::utc();
    let context = ctx(&cal, 0);
    let current = daily_input(&bars(), &context).expect("current");
    let chart = tokenmon_app::daily::rolling_input(&context, |offset| {
        (offset.get() == 0).then(|| current.clone())
    })
    .expect("chart");
    assert_eq!(chart.days, current.days[..3]);
    assert_eq!(chart.pace, current.pace);
}
