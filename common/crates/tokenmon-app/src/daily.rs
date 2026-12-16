//! Daily-chart input for the provider panels: converts each poller's
//! [`DailyBudgetDay`] bars (and Grok's [`DailyUsageWeek`]) into the UI's
//! [`DailyBudgetInput`] (spec 04 section 3.3).
//!
//! Pure and portable: the poller supplies the bars, this module decides pace,
//! navigation state and the over-budget flag.

use chrono::{DateTime, Days, Utc};
use tokenmon_core::ProviderId;
use tokenmon_core::usage::{
    AllowancePeriod, Calendar, DailyBudget, DailyBudgetDay, DailyTokenUsage, PaceHeadroom,
    WeekOffset,
};
use tokenmon_provider_grok::models::{DAILY_CAP_PERCENT, DailyUsageWeek};
use tokenmon_ui::panels::common::{
    AllowanceNoun, DailyBudgetInput, DayInput, FooterKind, TokensInput,
};

/// Smallest fill fraction that draws a bar for the generic chart.
const GENERIC_FILL_THRESHOLD: f64 = 0.005;

/// Spent beyond the allowance by more than this counts as over budget.
const OVER_BUDGET_EPSILON: f64 = 1e-9;

/// What the chart for one provider needs besides the bars.
#[derive(Debug, Clone, Copy)]
pub struct ChartContext<'a> {
    /// Provider the chart belongs to (decides the accent).
    pub provider: ProviderId,
    /// Weekly or monthly wording.
    pub noun: AllowanceNoun,
    /// Used percent of the pool, for the pace footer; `None` shows no pace
    /// and the footer falls back to the bars' caption (Swift `nil`).
    pub period_used_percent: Option<f64>,
    /// Known start of the allowance period (Cursor's billing cycle start,
    /// OpenCode's budget period start), when the provider reports one.
    pub period_start: Option<DateTime<Utc>>,
    /// When the pool resets, if known.
    pub resets_at: Option<DateTime<Utc>>,
    /// Browsed period: `0` current, negative earlier.
    pub week_offset: i32,
    /// Current instant.
    pub now: DateTime<Utc>,
    /// Local calendar.
    pub calendar: &'a Calendar<'a>,
}

/// The allowance wording of a provider's daily chart: Cursor and OpenCode
/// track a monthly plan, everyone else a weekly pool.
pub fn noun_for(provider: ProviderId) -> AllowanceNoun {
    match provider {
        ProviderId::Cursor | ProviderId::OpenCode => AllowanceNoun::Monthly,
        _ => AllowanceNoun::Weekly,
    }
}

fn tokens(t: &DailyTokenUsage) -> TokensInput {
    let count = |n: i64| u64::try_from(n).unwrap_or(0);
    TokensInput {
        source: t.source,
        total: count(t.total_tokens()),
        input: count(t.input_tokens),
        output: count(t.output_tokens),
        cache_read: count(t.cache_read_tokens),
        cache_write: count(t.cache_write_tokens),
        cost_usd: t.cost_usd.unwrap_or(0.0),
        has_unpriced: t.has_unpriced,
        models: t
            .models
            .iter()
            .map(|m| (m.name.clone(), count(m.tokens)))
            .collect(),
    }
}

fn day_input(day: &DailyBudgetDay, calendar: &Calendar<'_>) -> DayInput {
    DayInput {
        date: calendar.date_of(day.date),
        spent: day.spent_usd,
        budget: day.budget_usd,
        is_prior_window: day.is_prior_window,
        is_over_budget: day.spent_usd > day.budget_usd + OVER_BUDGET_EPSILON,
        tokens: day.tokens.as_ref().map(tokens),
    }
}

/// Even-pace headroom as `DailyBudgetBarsView.pace` computes it.
///
/// Weekly pools earn from the first non-prior bar; monthly pools from the
/// billing month start (the known start, else derived from `resets_at`), and
/// show no pace when none resolves. Elapsed days count through today, so the
/// final-day reset branch can fire.
fn pace(days: &[DailyBudgetDay], ctx: &ChartContext<'_>) -> Option<PaceHeadroom> {
    let used = ctx.period_used_percent?;
    let period = match ctx.noun {
        AllowanceNoun::Monthly => AllowancePeriod::Monthly,
        AllowanceNoun::Weekly => AllowancePeriod::Weekly,
    };
    let start = DailyBudget::pace_period_start(
        period,
        days,
        ctx.period_start,
        ctx.resets_at,
        ctx.now,
        ctx.calendar,
    );
    let elapsed = match (start, period) {
        (Some(s), _) => Some(DailyBudget::elapsed_days_through_today(
            s,
            ctx.now,
            ctx.calendar,
        )),
        (None, AllowancePeriod::Weekly) => None,
        (None, AllowancePeriod::Monthly) => return None,
    };
    DailyBudget::pace_headroom(days, used, elapsed, ctx.resets_at, ctx.now, ctx.calendar)
}

/// The chart for a provider's bars, or `None` when there are none.
///
/// Pace is shown only for the current period; browsing earlier periods hides
/// the live footer and enables the forward arrow.
pub fn daily_input(days: &[DailyBudgetDay], ctx: &ChartContext<'_>) -> Option<DailyBudgetInput> {
    if days.is_empty() {
        return None;
    }
    let current = ctx.week_offset >= 0;
    let pace = current.then(|| pace(days, ctx)).flatten();
    Some(DailyBudgetInput {
        week_ending: None,
        window_days: Vec::new(),
        days: days.iter().map(|d| day_input(d, ctx.calendar)).collect(),
        accent: ctx.provider.panel_accent(),
        noun: ctx.noun,
        pace,
        footer_kind: FooterKind::Generic,
        show_live_footer: current,
        has_navigation: true,
        can_go_next: !current,
        fill_threshold: GENERIC_FILL_THRESHOLD,
    })
}

/// The chart for Grok's per-product week, or `None` when it has no days.
pub fn grok_week_input(week: &DailyUsageWeek, ctx: &ChartContext<'_>) -> Option<DailyBudgetInput> {
    if week.days.is_empty() {
        return None;
    }
    let current = ctx.week_offset >= 0;
    let bars: Vec<DailyBudgetDay> = week
        .days
        .iter()
        .map(|d| DailyBudgetDay::new(d.day_start, d.total_percent(), DAILY_CAP_PERCENT))
        .collect();
    let pace = current.then(|| pace(&bars, ctx)).flatten();
    Some(DailyBudgetInput {
        week_ending: None,
        window_days: Vec::new(),
        days: bars.iter().map(|d| day_input(d, ctx.calendar)).collect(),
        accent: ProviderId::Grok.panel_accent(),
        noun: AllowanceNoun::Weekly,
        pace,
        footer_kind: FooterKind::GrokWeek {
            show_estimate_note: week.is_estimated || !week.has_daily_data,
        },
        show_live_footer: current,
        has_navigation: true,
        can_go_next: !current,
        // Unused for `GrokWeek`: the chart applies Swift's > 0.05% rule itself.
        fill_threshold: GENERIC_FILL_THRESHOLD,
    })
}

/// Project provider periods onto seven consecutive local dates. Use the native
/// period's pace and footer, even when the display crosses a quota reset.
/// Only real observations enter the day list (also used by MCP history).
pub fn rolling_input(
    ctx: &ChartContext<'_>,
    load: impl Fn(WeekOffset) -> Option<DailyBudgetInput>,
) -> Option<DailyBudgetInput> {
    let offset = WeekOffset::new(ctx.week_offset);
    let end = ctx
        .calendar
        .date_of(ctx.now)
        .checked_sub_days(Days::new(u64::from(offset.get().unsigned_abs()) * 7))?;
    let start = end.checked_sub_days(Days::new(6))?;
    let mut chart = load(offset)?;
    // Keep native dates separate from observations served to MCP/history.
    chart.window_days = chart
        .days
        .iter()
        .filter(|day| ctx.noun == AllowanceNoun::Monthly || !day.is_prior_window)
        .cloned()
        .collect();
    let first = chart.days.first()?.date;
    let last = chart.days.last()?.date;
    // Most windows span seven days. Grokbot can report six or eight,
    // so a distant page can land several provider windows away.
    let width = (last - first).num_days() + 1;
    let mut extra = std::collections::BTreeSet::new();
    for date in [start, end] {
        let delta = if offset == WeekOffset::CURRENT {
            // An early reset can shorten or extend the live window.
            if date < first { -1 } else { 0 }
        } else {
            (date - first).num_days().div_euclid(width.max(1))
        };
        let index = i64::from(offset.get()) + delta;
        if let Ok(index) = i32::try_from(index) {
            let other = WeekOffset::new(index);
            if other != offset {
                extra.insert(other);
            }
        }
    }
    for other in extra {
        if let Some(neighbor) = load(other) {
            for mut day in neighbor.days {
                if offset == WeekOffset::CURRENT {
                    day.is_prior_window = match ctx.noun {
                        AllowanceNoun::Weekly => true,
                        AllowanceNoun::Monthly => ctx
                            .period_start
                            .is_some_and(|at| day.date < ctx.calendar.date_of(at)),
                    };
                }
                chart.days.push(day);
            }
        }
    }
    chart.days.retain(|d| (start..=end).contains(&d.date));
    // A reset can include a lead-in from the previous window. Keep the
    // primary window's copy, including its tokens and prior-window flag.
    chart.days.sort_by_key(|d| d.date);
    chart.days.dedup_by_key(|d| d.date);
    chart.week_ending = Some(end);
    Some(chart)
}
