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
    AllowanceNoun, DailyBudgetInput, DayInput, FooterKind, TokensInput, WeekArrows,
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
    /// and the footer falls back to the bars' caption.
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
        days: days.iter().map(|d| day_input(d, ctx.calendar)).collect(),
        later_days: 0,
        accent: ctx.provider.panel_accent(),
        noun: ctx.noun,
        pace,
        footer_kind: FooterKind::Generic,
        show_live_footer: current,
        arrows: Some(WeekArrows {
            previous: true,
            next: !current,
        }),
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
        days: bars.iter().map(|d| day_input(d, ctx.calendar)).collect(),
        later_days: 0,
        accent: ProviderId::Grok.panel_accent(),
        noun: AllowanceNoun::Weekly,
        pace,
        footer_kind: FooterKind::GrokWeek {
            show_estimate_note: week.is_estimated || !week.has_daily_data,
        },
        show_live_footer: current,
        arrows: Some(WeekArrows {
            previous: true,
            next: !current,
        }),
        // Unused for `GrokWeek`: the chart applies its own > 0.05% rule.
        fill_threshold: GENERIC_FILL_THRESHOLD,
    })
}

/// Bars on every page of a Daily Budget chart.
pub const PAGE_DAYS: usize = 7;

/// The page of bars for the provider's own allowance window: seven days that
/// open on the day the window (or, for a monthly plan, the page) began, with
/// the days still to come included. Pace and the footer stay those of the
/// native window.
///
/// Days an early provider reset cut off are history, not part of the page. A
/// window the provider reports longer than a page keeps its first seven days,
/// or the seven ending today when those would leave today out, as on a weekly
/// reset day. A shorter one is padded with empty days after its last.
pub fn cycle_input(
    ctx: &ChartContext<'_>,
    load: impl Fn(WeekOffset) -> Option<DailyBudgetInput>,
) -> Option<DailyBudgetInput> {
    let mut chart = load(WeekOffset::new(ctx.week_offset))?;
    if ctx.noun == AllowanceNoun::Weekly {
        chart.days.retain(|day| !day.is_prior_window);
    }
    let today = ctx.calendar.date_of(ctx.now);
    if let Some(at) = chart.days.iter().position(|day| day.date == today) {
        chart.days.drain(..(at + 1).saturating_sub(PAGE_DAYS));
    }
    chart.days.truncate(PAGE_DAYS);
    let last = chart.days.last()?.clone();
    for offset in 1..=(PAGE_DAYS - chart.days.len()) {
        let date = last
            .date
            .checked_add_days(Days::new(u64::try_from(offset).unwrap_or(0)))?;
        chart.days.push(DayInput {
            date,
            spent: 0.0,
            is_over_budget: false,
            tokens: None,
            ..last.clone()
        });
    }
    chart.later_days = later_days(ctx, &chart.days);
    Some(chart)
}

/// Whole days between the last bar and the day the allowance period resets.
fn later_days(ctx: &ChartContext<'_>, days: &[DayInput]) -> u32 {
    let (Some(resets_at), Some(last)) = (ctx.resets_at, days.last()) else {
        return 0;
    };
    let between = (ctx.calendar.date_of(resets_at) - last.date).num_days() - 1;
    u32::try_from(between).unwrap_or(0)
}
