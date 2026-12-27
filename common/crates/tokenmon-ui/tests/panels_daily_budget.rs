//! Daily budget card, hover label, week paging, stale caption, models card.
#![allow(missing_docs, clippy::unwrap_used, clippy::assert_is_empty)]

mod panels_common;

use panels_common::*;
use tokenmon_core::ProviderId;
use tokenmon_core::usage::{PaceHeadroom, UsageSource};
use tokenmon_ui::panels::common::*;

/// Range label for one month and across months.
#[test]
fn test_range_label_same_month_and_cross_month() {
    assert_eq!(
        range_label(day(2026, 10, 13), day(2026, 10, 19)),
        "October 13 – 19"
    );
    assert_eq!(
        range_label(day(2026, 9, 29), day(2026, 10, 5)),
        "September 29 – Oct 5"
    );
}

/// Hover usage lines from the spec (DailyBudgetHoverTests.testUsageLineDescribesTheDay).
#[test]
fn test_usage_line_describes_the_day() {
    let mut d = week([0.0; 7]).remove(0);
    d.spent = 31.0;
    assert_eq!(
        usage_line(&d, AllowanceNoun::Weekly),
        "31.0% of weekly · 217% of daily allowance"
    );
    d.spent = 0.0;
    assert_eq!(
        usage_line(&d, AllowanceNoun::Weekly),
        "0% of the 14.3% daily allowance"
    );
    d.budget = 0.0;
    assert_eq!(usage_line(&d, AllowanceNoun::Weekly), "No budget");
    d.is_prior_window = true;
    d.spent = 12.0;
    assert_eq!(
        usage_line(&d, AllowanceNoun::Monthly),
        "12.0% of the previous monthly pool"
    );
}

/// Bars: fill height rule, future days, labels, prior-window opacity.
#[test]
fn test_bars_fill_labels_and_future_days() {
    let mut days = week([0.0, 5.0, 100.0, 0.001, 7.0, 0.0, 30.0]);
    days[3].is_prior_window = true;
    days[5].date = day(2026, 7, 15);
    days[6].date = day(2026, 7, 16); // future relative to 07-15
    let vm = build_daily_budget(&daily(days), &ctx()).unwrap();
    assert_eq!(vm.title, "Daily Budget");
    assert_eq!(vm.allowance_text.as_deref(), Some("14.3%"));
    assert_eq!(vm.range_label, "July 9 – 16");
    assert_eq!(vm.bars.len(), 7);
    assert_eq!(vm.bars[0].fill_height, 0.0);
    // 5 / 14.29 = 35% -> 23.8px
    assert!((vm.bars[1].fill_height - 68.0 * 5.0 / (100.0 / 7.0)).abs() < 1e-9);
    assert_eq!(vm.bars[2].fill_height, 68.0, "capped at the stem height");
    assert_eq!(vm.bars[3].fill_height, 0.0, "below the 0.005 threshold");
    assert_eq!(vm.bars[3].fill_opacity, 0.45);
    assert_eq!(vm.bars[5].hover.title, "Wednesday, Jul 15");
    assert_eq!(vm.bars[5].value_label, "0%");
    assert!(!vm.bars[5].future);
    assert!(vm.bars[5].hover.usage_line.is_some());
    assert_eq!(vm.bars[0].weekday, "Th");
    assert_eq!(vm.bars[0].value_label, "0%");
    assert_eq!(vm.bars[0].hover.title, "Thursday, Jul 9");
    // A date after today is an empty bar whatever its input says.
    assert!(vm.bars[6].future);
    assert_eq!(vm.bars[6].fill_height, 0.0);
    assert_eq!(vm.bars[6].value_label, "0%");
    assert!(vm.bars[6].hover.usage_line.is_none());
}

/// Tiny non-zero usage gets the 6px minimum.
#[test]
fn test_fill_has_six_pixel_minimum() {
    let vm = build_daily_budget(&daily(week([0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])), &ctx()).unwrap();
    assert_eq!(vm.bars[0].fill_height, 6.0);
}

/// Empty day lists hide the card.
#[test]
fn test_empty_days_hide_the_card() {
    assert!(build_daily_budget(&daily(vec![]), &ctx()).is_none());
}

/// Footer rules: pace caption, no-usage, over allowance, past weeks, Grok note.
#[test]
fn test_footer_rules() {
    let mut input = daily(week([0.0; 7]));
    assert_eq!(
        build_daily_budget(&input, &ctx())
            .unwrap()
            .footer
            .as_deref(),
        Some("No usage yet · 14.3%/day")
    );
    input.pace = Some(PaceHeadroom {
        daily_budget: 100.0 / 7.0,
        earned: 10.0,
        period_consumed: 10.0,
        headroom_today: 0.0,
        resets_at: None,
    });
    assert_eq!(
        build_daily_budget(&input, &ctx())
            .unwrap()
            .footer
            .as_deref(),
        Some("On pace: nothing extra to use today")
    );
    input.show_live_footer = false;
    assert!(build_daily_budget(&input, &ctx()).unwrap().footer.is_none());

    let mut over = daily(week([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 20.0]));
    over.days[6].is_over_budget = true;
    assert_eq!(
        build_daily_budget(&over, &ctx()).unwrap().footer.as_deref(),
        Some("Over today's allowance")
    );
    over.days[6].is_over_budget = false;
    assert!(build_daily_budget(&over, &ctx()).unwrap().footer.is_none());

    let mut grok = daily(week([1.0; 7]));
    grok.footer_kind = FooterKind::GrokWeek {
        show_estimate_note: true,
    };
    assert_eq!(
        build_daily_budget(&grok, &ctx()).unwrap().footer.as_deref(),
        Some("Bars update between polls · week totals above")
    );
    grok.footer_kind = FooterKind::GrokWeek {
        show_estimate_note: false,
    };
    assert!(build_daily_budget(&grok, &ctx()).unwrap().footer.is_none());
}

/// Token block: totals, cost, grid rows and the 3-model cap.
#[test]
fn test_hover_token_block() {
    let mut days = week([1.0; 7]);
    days[0].tokens = Some(TokensInput {
        source: UsageSource::ThisComputer,
        total: 1_234_567,
        input: 1_000,
        output: 2_000_000,
        cache_read: 999_500,
        cache_write: 5,
        cost_usd: 12.5,
        has_unpriced: true,
        models: vec![
            ("A".into(), 1_000_000),
            ("B".into(), 2_000),
            ("C".into(), 3),
            ("D".into(), 1),
        ],
    });
    days[1].tokens = Some(TokensInput::new(UsageSource::Account));
    let vm = build_daily_budget(&daily(days), &ctx()).unwrap();
    let t = vm.bars[0].hover.tokens.as_ref().unwrap();
    assert_eq!(t.total_text, "1.2M");
    assert_eq!(t.cost_text.as_deref(), Some("≈ $12.50+"));
    assert_eq!(t.rows[0], ("Input".to_owned(), "1K".to_owned()));
    assert_eq!(t.rows[1].1, "2.0M");
    assert_eq!(t.rows[2], ("Cache read".to_owned(), "1.0M".to_owned()));
    assert_eq!(t.rows[3], ("Cache write".to_owned(), "5".to_owned()));
    assert_eq!(t.models.len(), 3);
    assert!(
        vm.bars[1].hover.tokens.is_none(),
        "zero total hides the block"
    );
}

/// `WeekOffset` paging (DailyBudgetWeekOffsetTests).
#[test]
fn test_week_offset_never_moves_past_the_current_week() {
    assert_eq!(week_previous(0), -1);
    assert_eq!(week_previous(-2), -3);
    assert_eq!(week_next(0), 0);
    assert_eq!(week_next(-1), 0);
    assert_eq!(week_next(-4), -3);
    assert!(!week_can_go_next(0));
    assert!(week_can_go_next(-1));
}

/// Stale caption includes the age only when a refresh time is known.
#[test]
fn test_stale_caption() {
    let mut s = status();
    assert!(StaleVm::from_status(&s, &ctx()).is_none());
    s.last_error = Some("HTTP 500".into());
    let v = StaleVm::from_status(&s, &ctx()).unwrap();
    assert_eq!((v.message.as_str(), v.age_line), ("HTTP 500", None));
    s.last_refreshed_at = Some(at(2026, 7, 15, 11, 55));
    let v = StaleVm::from_status(&s, &ctx()).unwrap();
    assert_eq!(v.age_line.as_deref(), Some("Showing data from 5 min ago."));
}

/// Sign-in/out labels and tooltips.
#[test]
fn test_sign_in_and_out_strings() {
    assert_eq!(
        SignInAction::to_provider(ProviderId::ChatGpt).label,
        "Sign In to ChatGPT…"
    );
    assert_eq!(
        SignInAction::again(ProviderId::Cursor).label,
        "Sign In Again…"
    );
    assert_eq!(
        SignOutVm::new(ProviderId::Cursor).confirm_text,
        "Are you sure you want to sign out of Grok Build?"
    );
    assert_eq!(SignOutVm::TOOLTIP, "Sign out");
    assert_eq!(SignOutVm::CONFIRM_TOOLTIP, "Yes");
    assert_eq!(SignOutVm::CANCEL_TOOLTIP, "Cancel");
}

/// Models card shows 3 rows until `View all`, and hides rows while collapsed.
#[test]
fn test_models_card_truncation_and_collapse() {
    let rows: Vec<ModelRowVm> = (0..5)
        .map(|i| ModelRowVm {
            name: format!("m{i}"),
            cost_text: "$1.00".into(),
            tag: None,
            share_fraction: 0.2,
            color: tokenmon_core::Srgb::rgb(0.0, 0.0, 0.0),
            hover: None,
            logo: None,
        })
        .collect();
    let c = ModelsCardVm::new("T", UsageSource::Account, true, true, rows.clone(), false);
    assert_eq!((c.rows.len(), c.toggle_label), (3, Some("View all")));
    let c = ModelsCardVm::new("T", UsageSource::Account, true, true, rows.clone(), true);
    assert_eq!((c.rows.len(), c.toggle_label), (5, Some("Show less")));
    let c = ModelsCardVm::new("T", UsageSource::Account, true, false, rows.clone(), true);
    assert!(c.rows.is_empty() && !c.expanded);
    let c = ModelsCardVm::new(
        "T",
        UsageSource::Account,
        false,
        false,
        rows[..2].to_vec(),
        false,
    );
    assert!(c.expanded && c.toggle_label.is_none() && c.rows.len() == 2);
}

/// Issue #61: Grok's chart range is abbreviated on both ends (`Nov 3 – Nov 9`)
/// and a day at or below 0.05% of the weekly pool draws no stem.
#[test]
fn test_grok_chart_range_label_and_threshold() {
    let mut input = daily(week([0.03, 0.05, 0.06, 5.0, 0.0, 0.0, 0.0]));
    input.footer_kind = FooterKind::GrokWeek {
        show_estimate_note: false,
    };
    input.fill_threshold = 0.0;
    let vm = build_daily_budget(&input, &ctx()).unwrap();
    assert_eq!(vm.range_label, "Jul 9 \u{2013} Jul 15");
    assert_eq!(vm.bars[0].fill_height, 0.0);
    assert_eq!(vm.bars[1].fill_height, 0.0);
    assert!(vm.bars[2].fill_height > 0.0);
    assert!(vm.bars[3].fill_height > 0.0);
    assert_eq!(
        grok_range_label(day(2026, 11, 3), day(2026, 11, 9)),
        "Nov 3 \u{2013} Nov 9"
    );
}

/// A local midnight moves today's column from empty future to measured, and a
/// finished page shows every day, for both chart styles including monthly pools.
#[test]
fn daily_budget_uses_local_midnight_and_preserves_past_periods() {
    let mut context = ctx();
    context.calendar =
        tokenmon_core::usage::Calendar::fixed(chrono::FixedOffset::west_opt(7 * 3600).unwrap());
    for (kind, noun, range) in [
        (FooterKind::Generic, AllowanceNoun::Monthly, "July 9 – 15"),
        (
            FooterKind::GrokWeek {
                show_estimate_note: false,
            },
            AllowanceNoun::Weekly,
            "Jul 9 – Jul 15",
        ),
    ] {
        let mut input = daily(week([0.0; 7]));
        input.footer_kind = kind;
        input.noun = noun;
        context.now = at(2026, 7, 9, 6, 59);
        let vm = build_daily_budget(&input, &context).unwrap();
        assert!(vm.bars.iter().all(|b| b.future), "before the first day");
        context.now = at(2026, 7, 9, 7, 0);
        let vm = build_daily_budget(&input, &context).unwrap();
        assert!(!vm.bars[0].future && vm.bars[1].future);
        assert_eq!(vm.bars.len(), 7);
        assert_eq!(vm.range_label, range);
        context.now = at(2026, 7, 16, 7, 0);
        input.show_live_footer = false;
        input.arrows = Some(WeekArrows {
            previous: true,
            next: true,
        });
        let vm = build_daily_budget(&input, &context).unwrap();
        assert!(vm.bars.iter().all(|b| !b.future));
        assert_eq!(vm.range_label, range);
        assert!(vm.arrows.is_some_and(|a| a.next) && vm.footer.is_none());
    }
}

/// Three days into a window and 17.1% over pace: the Usage view pours the
/// overspend into the last day first, then the one before it.
fn over_pace() -> (DailyBudgetInput, PanelContext<'static>) {
    let mut c = ctx();
    c.now = at(2026, 7, 11, 12, 0);
    let mut input = daily(week([21., 19., 20., 0., 0., 0., 0.]));
    input.pace = Some(PaceHeadroom {
        daily_budget: 100.0 / 7.0,
        earned: 300.0 / 7.0,
        period_consumed: 60.,
        headroom_today: 300.0 / 7.0 - 60.,
        resets_at: Some(at(2026, 7, 16, 0, 0)),
    });
    (input, c)
}

/// The overspend fills the last day, then backwards; fully free days keep no fill.
#[test]
fn pour_overspend_into_the_last_day_first() {
    let (input, c) = over_pace();
    let vm = build_daily_budget(&input, &c).unwrap();
    assert!(vm.can_forecast);
    let forecast = |i: usize| vm.bars[i].poured.as_ref().expect("a day to come");
    // Jul 9 to 11 are measured days; Jul 12 to 15 are still to come.
    assert!(vm.bars[..3].iter().all(|b| b.poured.is_none()));
    let (last, before, first_free, second_free) =
        (forecast(6), forecast(5), forecast(4), forecast(3));
    assert_eq!(last.tone, PourTone::Empty);
    assert_eq!(last.fill_height, 68.0);
    assert_eq!(last.value_label, "14%");
    assert_eq!(before.tone, PourTone::Partial);
    // 17.14 of overspend, less the last day's 14.29, leaves 2.86 of this day used up.
    let used_up = (60.0 - 300.0 / 7.0) - 100.0 / 7.0;
    assert!((before.fill_height - 68.0 * used_up / (100.0 / 7.0)).abs() < 1e-9);
    assert_eq!(before.value_label, "3%");
    for bar in [first_free, second_free] {
        assert_eq!(bar.tone, PourTone::Free);
        assert_eq!(bar.fill_height, 0.0);
        assert_eq!(bar.value_label, "0%");
    }
    assert_eq!(vm.footer_tone, Some(FooterTone::Risk));
}

/// A day still to come has no use of its own, and its Usage hover says what is left.
#[test]
fn pour_words_each_day_still_to_come() {
    let (input, c) = over_pace();
    let vm = build_daily_budget(&input, &c).unwrap();
    for bar in &vm.bars[3..] {
        assert!(bar.future);
        assert_eq!(bar.fill_height, 0.0);
        assert_eq!(bar.value_label, "0%");
        assert!(bar.hover.usage_line.is_none() && bar.hover.tokens.is_none());
    }
    let line = |i: usize| vm.bars[i].poured.as_ref().unwrap().hover.usage_line.clone();
    assert_eq!(line(4).as_deref(), Some("Full 14.3% allowance free"));
    assert_eq!(
        line(5).as_deref(),
        Some("2.9% used by earlier days · 11.4% left")
    );
    assert_eq!(
        line(6).as_deref(),
        Some("14.3% used by earlier days · 0.0% left")
    );
}

/// Days of the period after the page take the overspend before any bar does.
#[test]
fn pour_fills_the_later_days_of_a_monthly_page_first() {
    let (mut input, c) = over_pace();
    input.later_days = 2;
    let vm = build_daily_budget(&input, &c).unwrap();
    assert!(
        vm.bars[3..]
            .iter()
            .all(|b| b.poured.as_ref().unwrap().tone == PourTone::Free)
    );
    input.later_days = 1;
    let vm = build_daily_budget(&input, &c).unwrap();
    assert_eq!(vm.bars[6].poured.as_ref().unwrap().tone, PourTone::Partial);
    assert_eq!(vm.bars[5].poured.as_ref().unwrap().tone, PourTone::Free);
}

/// Nothing pours while the pool is on pace or its pace is unknown.
#[test]
fn pour_shows_every_day_free_without_an_overspend() {
    let (mut input, c) = over_pace();
    let pace = input.pace.as_mut().unwrap();
    pace.period_consumed = pace.earned - 5.0;
    pace.headroom_today = 5.0;
    let vm = build_daily_budget(&input, &c).unwrap();
    for bar in vm.bars[3..].iter().map(|b| b.poured.as_ref().unwrap()) {
        assert_eq!((bar.tone, bar.fill_height), (PourTone::Free, 0.0));
    }
    input.pace = None;
    let vm = build_daily_budget(&input, &c).unwrap();
    assert!(
        vm.bars[3..]
            .iter()
            .all(|b| b.poured.as_ref().unwrap().tone == PourTone::Free)
    );
}

/// An earlier page offers no Forecast, and a day without an allowance has none.
#[test]
fn pour_is_only_for_the_live_page_and_days_with_an_allowance() {
    let (mut input, c) = over_pace();
    input.days[6].budget = 0.0;
    let vm = build_daily_budget(&input, &c).unwrap();
    assert!(vm.bars[6].poured.is_none() && vm.bars[5].poured.is_some());
    input.show_live_footer = false;
    let vm = build_daily_budget(&input, &c).unwrap();
    assert!(!vm.can_forecast);
    assert!(vm.bars.iter().all(|b| b.poured.is_none()));
    assert_eq!(vm.footer_tone, None);
}

/// Behind pace before today yet with some of today's allowance left: the
/// Forecast still pours the earlier overspend into the last day, and only
/// today's spend beyond its own allowance adds to it.
#[test]
fn pour_earlier_overspend_while_today_has_room() {
    let daily_share = 100.0 / 7.0;
    let pace_for = |consumed: f64| PaceHeadroom {
        daily_budget: daily_share,
        earned: 6.0 * daily_share,
        period_consumed: consumed,
        headroom_today: 6.0 * daily_share - consumed,
        resets_at: Some(at(2026, 7, 16, 0, 0)),
    };
    let mut c = ctx();
    c.now = at(2026, 7, 14, 12, 0);
    let last_day = |today_spent: f64| {
        let mut input = daily(week([9., 17., 18., 18., 14., today_spent, 0.]));
        input.pace = Some(pace_for(76.0 + today_spent));
        let vm = build_daily_budget(&input, &c).unwrap();
        vm.bars[6].poured.clone().expect("a day to come")
    };
    // 76% used against 71.4% earned before today: 4.6% of Saturday is gone.
    let earlier = 76.0 - 5.0 * daily_share;
    for today_spent in [0.0, 9.7] {
        let bar = last_day(today_spent);
        assert_eq!(bar.tone, PourTone::Partial);
        assert_eq!(bar.value_label, "5%");
        assert!((bar.fill_height - 68.0 * earlier / daily_share).abs() < 1e-9);
    }
    // Today 20% against its 14.3%: the extra 5.7% eats further into Saturday.
    let bar = last_day(20.0);
    let used_up = earlier + (20.0 - daily_share);
    assert!((bar.fill_height - 68.0 * used_up / daily_share).abs() < 1e-9);
    assert_eq!(bar.value_label, "10%");
}

/// Claude's week of Dec 13 to 19 seen on its last day: earlier days used
/// 2.3% of today's allowance. Today's bar shows its own use with that share
/// behind it, and the pace line says what is left before the reset.
fn last_day() -> (DailyBudgetInput, PanelContext<'static>) {
    let mut c = ctx();
    c.now = at(2026, 7, 15, 12, 0);
    let mut input = daily(week([9., 17., 18., 18., 14., 12., 1.]));
    input.pace = Some(PaceHeadroom {
        daily_budget: 100.0 / 7.0,
        earned: 100.0,
        period_consumed: 89.0,
        headroom_today: 0.6,
        resets_at: Some(at(2026, 7, 16, 1, 0)),
    });
    (input, c)
}

#[test]
fn pour_on_the_last_day_shows_todays_share_taken_by_earlier_days() {
    let (input, c) = last_day();
    let vm = build_daily_budget(&input, &c).unwrap();
    let today = vm.bars[6]
        .poured
        .as_ref()
        .expect("today under the Forecast");
    let budget = 100.0 / 7.0;
    let taken = 88.0 - 6.0 * budget;
    assert!(today.today);
    assert_eq!(today.tone, PourTone::Partial);
    assert_eq!(today.value_label, vm.bars[6].value_label);
    assert!((today.fill_height - 68.0 * (1.0 + taken) / budget).abs() < 1e-9);
    let hover = today.hover.usage_line.as_deref().unwrap();
    assert_eq!(
        hover,
        format!(
            "{taken:.1}% used by earlier days · 1.0% used today · {:.1}% left",
            budget - 1.0 - taken
        )
    );
    assert!(vm.bars[..6].iter().all(|b| b.poured.is_none()));
}

#[test]
fn pace_line_on_the_last_day_says_what_is_left_before_the_reset() {
    let (input, c) = last_day();
    let vm = build_daily_budget(&input, &c).unwrap();
    let line = vm.footer.expect("a pace line");
    assert!(line.starts_with("11.0% left until the reset at "), "{line}");
}

/// Today keeps no Forecast while earlier days are on pace, and a day before
/// the last keeps today's allowance whole until the days ahead are used up.
#[test]
fn today_has_no_pour_until_the_days_ahead_are_used_up() {
    let (mut input, c) = over_pace();
    let vm = build_daily_budget(&input, &c).unwrap();
    assert!(vm.bars[2].poured.is_none());
    let pace = input.pace.as_mut().unwrap();
    pace.period_consumed = pace.earned;
    let vm = build_daily_budget(&input, &c).unwrap();
    assert!(vm.bars[2].poured.is_none());
}

/// Two days into a 10% a day window with half the pool used: 25% a day covers
/// one more day after tomorrow's and lands exactly on 100%.
fn half_used() -> (DailyBudgetInput, PanelContext<'static>) {
    let (mut input, c) = over_pace();
    input.pace = Some(PaceHeadroom {
        daily_budget: 10.0,
        earned: 20.0,
        period_consumed: 50.0,
        headroom_today: -30.0,
        resets_at: Some(at(2026, 7, 16, 0, 0)),
    });
    (input, c)
}

fn covered(vm: &DailyBudgetVm) -> Vec<Option<bool>> {
    vm.bars[3..]
        .iter()
        .map(|b| b.ahead.as_ref().expect("a day to come").covered)
        .collect()
}

/// The Forecast covers a day while the projection is at most 100%.
#[test]
fn forecast_covers_a_day_up_to_exactly_the_whole_pool() {
    let (input, c) = half_used();
    let vm = build_daily_budget(&input, &c).unwrap();
    assert!(vm.bars[..3].iter().all(|b| b.ahead.is_none()));
    assert_eq!(
        covered(&vm),
        [Some(true), Some(true), Some(false), Some(false)]
    );
    let line = |i: usize| vm.bars[i].ahead.as_ref().unwrap().hover.usage_line.clone();
    assert_eq!(
        line(4).as_deref(),
        Some("On track \u{b7} \u{2248}25.0% / 24h")
    );
    assert_eq!(
        line(5).as_deref(),
        Some("At risk \u{b7} \u{2248}25.0% / 24h")
    );
}

/// Without a pace, and from the day of the reset, there is no projection.
#[test]
fn forecast_is_empty_without_a_pace_and_from_the_reset() {
    let (mut input, c) = half_used();
    input.pace.as_mut().unwrap().resets_at = Some(at(2026, 7, 14, 0, 0));
    let vm = build_daily_budget(&input, &c).unwrap();
    assert_eq!(covered(&vm), [Some(true), Some(true), None, None]);
    input.pace = None;
    let vm = build_daily_budget(&input, &c).unwrap();
    assert_eq!(covered(&vm), [None; 4]);
    assert!(
        vm.bars[3]
            .ahead
            .as_ref()
            .unwrap()
            .hover
            .usage_line
            .is_none()
    );
    input.show_live_footer = false;
    let vm = build_daily_budget(&input, &c).unwrap();
    assert!(vm.bars.iter().all(|b| b.ahead.is_none()));
}

/// The footer colour of a weekly page on the day of its last used entry.
fn weekly_tone(used: &[f64]) -> Option<FooterTone> {
    let share = 100.0 / 7.0;
    let mut spent = [0.0; 7];
    spent[..used.len()].copy_from_slice(used);
    let mut c = ctx();
    c.now = at(2026, 7, 8 + u32::try_from(used.len()).unwrap(), 12, 0);
    let mut input = daily(week(spent));
    let earned = share * used.len() as f64;
    let consumed: f64 = used.iter().sum();
    input.pace = Some(PaceHeadroom {
        daily_budget: share,
        earned,
        period_consumed: consumed,
        headroom_today: earned - consumed,
        resets_at: Some(at(2026, 7, 16, 0, 0)),
    });
    build_daily_budget(&input, &c).unwrap().footer_tone
}

/// The footer colour follows the spare pool, whatever today alone used.
#[test]
fn footer_colour_follows_the_spare_pool() {
    use FooterTone::{Good, Risk, Warning};
    let cases: [(&[f64], FooterTone); 10] = [
        (&[2.0, 15.0], Good),
        (&[10.0, 8.0], Good),
        (&[2.0, 2.0, 12.0], Good),
        (&[13.0, 14.0], Warning),
        (&[10.0, 17.0], Warning),
        (&[20.0, 20.0, 2.0], Warning),
        (&[14.0, 14.0], Warning),
        (&[22.0, 22.0, 3.0], Risk),
        (&[0.0], Good),
        (&[16.0], Risk),
    ];
    for (used, tone) in cases {
        assert_eq!(weekly_tone(used), Some(tone), "{used:?}");
    }
}

/// On the last day, a pool with something left is amber below an even pace and
/// green above it, however much today used.
#[test]
fn footer_colour_is_never_red_while_the_last_day_has_pool_left() {
    let mut c = ctx();
    c.now = at(2026, 7, 15, 12, 0);
    let mut input = daily(week([10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 16.0]));
    for (left, spare, tone) in [
        (5.0, -2.0, FooterTone::Warning),
        (30.0, 23.0, FooterTone::Good),
    ] {
        input.pace = Some(PaceHeadroom {
            daily_budget: 100.0 / 7.0,
            earned: 100.0,
            period_consumed: 100.0 - left,
            headroom_today: spare,
            resets_at: Some(at(2026, 7, 16, 0, 0)),
        });
        assert_eq!(
            build_daily_budget(&input, &c).unwrap().footer_tone,
            Some(tone)
        );
    }
}

/// With no pace the footer colour follows today's use of its allowance.
#[test]
fn footer_colour_without_a_pace_follows_today() {
    let mut c = ctx();
    c.now = at(2026, 7, 9, 12, 0);
    for (spent, tone) in [
        (1.0, FooterTone::Good),
        (12.0, FooterTone::Warning),
        (15.0, FooterTone::Risk),
    ] {
        let mut used = [0.0; 7];
        used[0] = spent;
        let mut input = daily(week(used));
        input.pace = None;
        assert_eq!(
            build_daily_budget(&input, &c).unwrap().footer_tone,
            Some(tone)
        );
    }
}
