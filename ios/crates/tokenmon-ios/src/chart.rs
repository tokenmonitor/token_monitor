//! The daily budget chart, as the desktop's view model decides it. Swift only
//! draws what is here.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use tokenmon_viewmodel::panels::common::{
    DailyBudgetInput, DailyBudgetVm, DayBarVm, FooterTone, PourTone, geometry, grok_range_label,
};

/// The color of a figure that says how things stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// There is pool to spare.
    Good,
    /// Little to spare.
    Warning,
    /// Over pace, or nothing left.
    Risk,
}

/// What earlier days' overspend has used of a day.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Poured {
    /// Height of its fill, from 0 to 1; on today it includes today's own use.
    pub fill: f64,
    /// The figure under the column.
    pub label: String,
    /// How much of the day is used up.
    pub tone: Tone,
    /// The column is today, whose figure stays its own use.
    pub today: bool,
    /// What a tap on the day says in the Usage view.
    pub detail: Option<String>,
}

/// One day of the chart.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Column {
    /// Two letters of the weekday.
    pub weekday: String,
    /// The day in full, e.g. `Wednesday, Mar 11`.
    pub title: String,
    /// What a tap on the day says of its own use; `None` when never read.
    pub detail: Option<String>,
    /// What a tap says in the Forecast view, for a day still to come.
    pub ahead_detail: Option<String>,
    /// The day's use as text; `None` when its usage was never read.
    pub used: Option<String>,
    /// Height of the day's own fill, from 0 to 1.
    pub fill: f64,
    /// The day belongs to the window before an early reset.
    pub faded: bool,
    /// The day is still to come.
    pub future: bool,
    /// Overspend poured into the day, for the Usage view.
    pub poured: Option<Poured>,
    /// The Forecast draws this day.
    pub ahead: bool,
    /// Whether the current pace covers it; `None` without a pace.
    pub covered: Option<bool>,
}

/// The daily budget card.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DailyChart {
    /// The card's title.
    pub title: String,
    /// One day's allowance, as a percent of the pool.
    pub allowance: Option<String>,
    /// The dates shown.
    pub range: String,
    /// The days, oldest first.
    pub columns: Vec<Column>,
    /// The pace line.
    pub footer: Option<String>,
    /// Its color.
    pub tone: Option<Tone>,
    /// An earlier week can be shown.
    pub can_previous: bool,
    /// A later week can be shown.
    pub can_next: bool,
    /// The Forecast view is offered.
    pub can_forecast: bool,
}

fn column(bar: DayBarVm, spent: f64, was_read: bool) -> Column {
    // A day without a reading is blank unless growth was credited to it.
    let blank = !bar.future && !was_read && spent <= 0.0;
    Column {
        weekday: bar.weekday,
        title: bar.hover.title,
        detail: bar.hover.usage_line.filter(|_| !blank),
        ahead_detail: bar.ahead.as_ref().and_then(|a| a.hover.usage_line.clone()),
        used: (!blank).then_some(bar.value_label),
        fill: bar.fill_height / geometry::STEM_HEIGHT,
        faded: bar.fill_opacity < 1.0,
        future: bar.future,
        poured: bar.poured.map(|p| Poured {
            fill: p.fill_height / geometry::STEM_HEIGHT,
            label: p.value_label,
            tone: match p.tone {
                PourTone::Free => Tone::Good,
                PourTone::Partial => Tone::Warning,
                PourTone::Empty => Tone::Risk,
            },
            today: p.today,
            detail: p.hover.usage_line,
        }),
        ahead: bar.ahead.is_some(),
        covered: bar.ahead.and_then(|a| a.covered),
    }
}

/// The chart of `vm`, built from `input`; `was_read` says which days' usage
/// was read.
pub(crate) fn chart(
    input: &DailyBudgetInput,
    vm: DailyBudgetVm,
    was_read: impl Fn(NaiveDate) -> bool,
) -> DailyChart {
    // One form of the dates on a phone, short enough for one line.
    let range = match (input.days.first(), input.days.last()) {
        (Some(first), Some(last)) => grok_range_label(first.date, last.date),
        _ => vm.range_label,
    };
    let columns = vm
        .bars
        .into_iter()
        .zip(&input.days)
        .map(|(bar, day)| column(bar, day.spent, was_read(day.date)))
        .collect();
    DailyChart {
        title: vm.title,
        allowance: vm.allowance_text,
        range,
        columns,
        footer: vm.footer,
        tone: vm.footer_tone.map(|t| match t {
            FooterTone::Good => Tone::Good,
            FooterTone::Warning => Tone::Warning,
            FooterTone::Risk => Tone::Risk,
        }),
        can_previous: vm.arrows.is_some_and(|a| a.previous),
        can_next: vm.arrows.is_some_and(|a| a.next),
        can_forecast: vm.can_forecast,
    }
}
