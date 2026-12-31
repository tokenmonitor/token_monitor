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
    assert!(!input.arrows.expect("arrows").next);
    assert!(input.arrows.is_some());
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
    assert!(input.arrows.expect("arrows").next);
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
    assert!(input.arrows.expect("arrows").next);
}

/// Every provider's page opens on the first day of its window and holds seven
/// bars, whatever length the provider reports for the window, on the live page
/// and on earlier ones.
#[test]
fn pages_open_on_the_window_start_and_hold_seven_bars() {
    use tokenmon_app::daily::cycle_input;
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
            for offset in [0, -1, -2] {
                let mut context = ctx(&cal, offset);
                context.provider = provider;
                context.noun = noun_for(provider);
                let chart = cycle_input(&context, |n| {
                    // The live window opened two days ago.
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
                let first =
                    now().date_naive() + chrono::Duration::days(i64::from(offset) * width - 2);
                let label = format!("{provider:?}, {offset}, {width}");
                assert_eq!(chart.days.len(), 7, "{label}");
                for (date, day) in first.iter_days().zip(&chart.days) {
                    assert_eq!(day.date, date, "{label}");
                }
                let vm = build_daily_budget(&chart, &panel).expect("visible");
                assert_eq!(vm.bars.len(), 7, "{label}");
                for (date, bar) in first.iter_days().zip(&vm.bars) {
                    assert_eq!(bar.future, date > now().date_naive(), "{label}");
                }
                assert_eq!(vm.arrows.map(|a| a.next), Some(offset < 0), "{label}");
                assert_eq!(vm.can_forecast, offset == 0, "{label}");
                if offset == 0 && provider != ProviderId::Grok {
                    assert_eq!(vm.range_label, "July 6 – 12", "{label}");
                    assert_eq!(vm.bars[0].value_label, "1%", "{label}");
                    assert_eq!(vm.bars[3].value_label, "0%", "{label}");
                }
            }
        }
    }
}

/// A window the provider reports shorter than a page is padded with empty days
/// after it, and days an early reset cut off are not on the page.
#[test]
fn short_window_is_padded_and_prior_window_days_are_dropped() {
    use tokenmon_app::daily::cycle_input;
    let cal = Calendar::utc();
    let context = ctx(&cal, 0);
    let mut prior = DailyBudgetDay::new(now() - chrono::Duration::days(1), 8.0, 14.3);
    prior.is_prior_window = true;
    let live =
        daily_input(&[prior, DailyBudgetDay::new(now(), 2.0, 14.3)], &context).expect("live");
    let chart = cycle_input(&context, |_| Some(live.clone())).expect("page");
    assert_eq!(chart.days.len(), 7);
    assert_eq!(chart.days[0].date, now().date_naive());
    assert!(chart.days.iter().all(|d| !d.is_prior_window));
    assert_eq!(chart.days[1].spent, 0.0);
    assert!((chart.days[1].budget - 14.3).abs() < 1e-9);
    assert_eq!(chart.pace, live.pace);
}

/// On the reset day a window has an eighth day. Every provider's page stays
/// seven bars, dropping the window's first day and never today, with no day
/// ahead and the card saying what is left until the reset.
#[test]
fn an_eight_day_window_pages_through_today() {
    use tokenmon_app::daily::cycle_input;
    use tokenmon_ui::panels::common::{PanelContext, build_daily_budget};
    let cal = Calendar::utc();
    let start = now() - chrono::Duration::days(7);
    let panel = PanelContext {
        now: now(),
        calendar: cal,
    };
    for provider in ProviderId::USAGE_PROVIDERS {
        if provider == ProviderId::Gemini {
            continue;
        }
        let mut context = ctx(&cal, 0);
        context.provider = provider;
        context.noun = noun_for(provider);
        context.resets_at = Some(now() + chrono::Duration::hours(6));
        let live = if provider == ProviderId::Grok {
            let mut w = week(8, false, true);
            for (i, d) in (0_i64..).zip(&mut w.days) {
                d.day_start = start + chrono::Duration::days(i);
            }
            grok_week_input(&w, &context)
        } else {
            let days: Vec<_> = (0..8_i64)
                .map(|i| DailyBudgetDay::new(start + chrono::Duration::days(i), 1.0, 100.0 / 7.0))
                .collect();
            daily_input(&days, &context)
        }
        .expect("live");

        let chart = cycle_input(&context, |_| Some(live.clone())).expect("page");

        assert_eq!(chart.days, live.days[1..], "{provider:?}");
        assert_eq!(chart.pace, live.pace, "{provider:?}");
        assert_eq!(chart.later_days, 0, "{provider:?}");
        let vm = build_daily_budget(&chart, &panel).expect("visible");
        assert!(vm.bars.iter().all(|b| !b.future && b.ahead.is_none()));
        if context.noun == AllowanceNoun::Weekly {
            let line = vm.footer.expect("a footer");
            assert!(line.starts_with("70.0% left until the reset at "), "{line}");
        }
    }
}

/// The page keeps the provider's own days, pace and footer rules; a provider
/// without a window has no page.
#[test]
fn page_keeps_native_days_and_pace() {
    use tokenmon_app::daily::cycle_input;
    let cal = Calendar::utc();
    let context = ctx(&cal, 0);
    let current = daily_input(&bars(), &context).expect("current");
    let chart = cycle_input(&context, |_| Some(current.clone())).expect("chart");
    assert_eq!(chart.days, current.days);
    assert_eq!(chart.pace, current.pace);
    assert!(cycle_input(&context, |_| None).is_none());
}

/// A page counts the whole days of the allowance period left after its last
/// bar: none for a weekly window, the rest of the month for a monthly page.
#[test]
fn page_counts_the_days_after_it() {
    use tokenmon_app::daily::cycle_input;
    let cal = Calendar::utc();
    let weekly = ChartContext {
        resets_at: Utc.with_ymd_and_hms(2026, 7, 13, 0, 0, 0).single(),
        ..ctx(&cal, 0)
    };
    let page = |context: &ChartContext<'_>| {
        cycle_input(context, |_| daily_input(&bars(), context)).expect("page")
    };
    assert_eq!(page(&weekly).later_days, 0);
    let monthly = ChartContext {
        noun: AllowanceNoun::Monthly,
        period_start: Utc.with_ymd_and_hms(2026, 7, 1, 0, 0, 0).single(),
        resets_at: Utc.with_ymd_and_hms(2026, 8, 1, 0, 0, 0).single(),
        ..ctx(&cal, 0)
    };
    // The bars end on Jul 12, so Jul 13 to Jul 31 remain.
    assert_eq!(page(&monthly).later_days, 19);
    let unknown = ChartContext {
        resets_at: None,
        ..monthly
    };
    assert_eq!(page(&unknown).later_days, 0);
}
