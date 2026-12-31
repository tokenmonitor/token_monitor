//! Joining the Mac's history to the phone's own.
//!
//! Both read the same counters. The phone takes the Mac's days and hours up to
//! the Mac's last reading, then counts on from that reading with its own later
//! ones, by the rules the desktop counts that provider with. Nothing is added
//! twice.
//!
//! Grok's desktop draws its days from its history rows, not from a daily
//! store, so its join can differ until the Mac's next file: after an early
//! reset that does not lower the figure, after a correction down within a week
//! (the Mac hides the earlier days), in half points of a wobbling figure, and
//! where the first read of a week comes a day late (the Mac leaves it blank).

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::NaiveDate;

use super::account::{KeptApart, SameAccountAnswer, Sides, SignInMark, may_join};
use super::file::{ModelSplit, ProviderHistory, Reading, Spend, SyncDay, SyncHistory};
use super::key::AccountCode;
use crate::clock::Clock;
use crate::provider::ProviderId;
use crate::storage::{
    DailyQuotaDeltaStore, HourlyDeltaActivityStore, QuotaWindow, QuotaWindowTransition, SKEW_SECS,
    day_key,
};

/// What the phone holds of a provider it is signed in to.
#[derive(Debug, Clone, Copy)]
pub struct PhoneHistory<'a> {
    /// The signed-in account, where the provider names it.
    pub account: Option<AccountCode>,
    /// The mark of the phone's sign-in.
    pub sign_in: SignInMark,
    /// What the user last answered about this provider.
    pub answer: Option<SameAccountAnswer>,
    /// The points its own store counted on each day.
    pub days: &'a BTreeMap<NaiveDate, f64>,
    /// Its own readings, oldest first.
    pub readings: &'a [Reading],
}

/// The days and hours to draw, in percentage points.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Merged {
    /// Each day's total.
    pub days: BTreeMap<NaiveDate, f64>,
    /// Each day's hours, where any are known.
    pub hours: BTreeMap<NaiveDate, [f64; 24]>,
    /// The Mac's model split, while the week of its last reading still runs.
    pub models: Option<ModelSplit>,
}

/// The Mac's history of a provider joined to the phone's. `phone` is `None`
/// for a provider the phone is not signed in to, which gives the Mac's alone.
///
/// Days before the Mac's first stay the phone's. `period_days` is the length
/// of the window the day counter follows.
///
/// # Errors
/// [`KeptApart`] when the two name different accounts, or cannot tell and the
/// user has not said yes for these two sign-ins.
pub fn merge(
    mac: &ProviderHistory,
    phone: Option<PhoneHistory<'_>>,
    period_days: i64,
    clock: &Arc<dyn Clock>,
) -> Result<Merged, KeptApart> {
    if let Some(phone) = &phone {
        may_join(Sides {
            mac_account: mac.account,
            mac_sign_in: mac.sign_in,
            phone_account: phone.account,
            phone_sign_in: phone.sign_in,
            answer: phone.answer,
        })?;
    }
    let date_of = |key: &str| key.parse::<NaiveDate>().ok();
    let last_key = day_key(clock.as_ref(), mac.last.at);
    let last_date = date_of(&last_key);
    let mac_days = up_to(last_date, &mac.days);
    let first = mac_days.keys().next().copied().or(last_date);

    let mut days = DailyQuotaDeltaStore::seeded(
        Arc::clone(clock),
        mac_days
            .iter()
            .map(|(date, (used, _))| (date.to_string(), *used))
            .collect(),
        mac.last.day_percent,
        window_of(&mac.last),
    );
    let running = mac.last.resets_at.is_some_and(|at| at > clock.now());
    let mut merged = Merged {
        days: BTreeMap::new(),
        models: mac.models.clone().filter(|_| running),
        hours: mac_days
            .iter()
            .map(|(d, (_, hours))| (*d, *hours))
            .collect(),
    };
    let mut weights = last_date
        .and_then(|date| merged.hours.get(&date).copied())
        .unwrap_or([0.0; 24]);
    // The count goes on from what it held, not from the history's highest.
    if let Some(figure) = mac.hour_used
        && let Some(slot) = weights.get_mut(usize::from(figure.hour))
    {
        *slot = figure.used;
    }
    let mut hours = HourlyDeltaActivityStore::seeded(
        Arc::clone(clock),
        last_key,
        weights,
        mac.last.hour_percent,
    );

    let later = phone
        .iter()
        .flat_map(|p| p.readings)
        .filter(|r| r.at > mac.last.at);
    // Holds while the phone has only read what the pool's fraction shows.
    let mut raising = mac.pooled;
    for reading in later {
        let raised = raising.then(|| raised_to(&mac.last, reading)).flatten();
        raising = raised.is_some();
        let reading = raised.unwrap_or(*reading);
        let window = window_of(&reading);
        let window = (window.start.is_some() || window.resets_at.is_some()).then_some(window);
        let turned = days.record(reading.day_percent, reading.at, window, period_days);
        // The split is of the week the Mac read, which this one has followed.
        if turned != QuotaWindowTransition::None {
            merged.models = None;
        }
        let Some(percent) = reading.hour_percent else {
            continue;
        };
        // Grok Bot starts its hours over with the window; the others count on.
        if mac.pooled || mac.provider == ProviderId::Grokbot {
            match turned {
                QuotaWindowTransition::Rollover => hours.begin_new_window(false),
                QuotaWindowTransition::EarlyReset => hours.begin_new_window(true),
                QuotaWindowTransition::None => {}
            }
        }
        hours.record(percent, reading.at);
        if let Some(date) = date_of(hours.day_key()) {
            // The history keeps the most each hour ever showed.
            let day = merged.hours.entry(date).or_insert([0.0; 24]);
            for (kept, counted) in day.iter_mut().zip(hours.hour_weights()) {
                *kept = kept.max(counted);
            }
        }
    }

    if let Some(phone) = &phone {
        let older = phone.days.iter().filter(|(date, _)| Some(**date) < first);
        merged.days.extend(older.map(|(date, used)| (*date, *used)));
    }
    merged.days.extend(
        days.day_totals()
            .iter()
            .filter_map(|(key, used)| Some((date_of(key)?, *used))),
    );
    Ok(merged)
}

/// The rows of the Mac's month spend the phone may show.
///
/// There are none once the phone's calendar is in another month than the one
/// the file was written in. `kept_apart` names the providers whose join was
/// refused: their rows are left out, and the shared pool's too when Grok's or
/// Grok Bot's is. A spender without a history is the Mac's to show. With
/// `own_openrouter` the phone has its own figure for `OpenRouter`, which
/// stands in for the Mac's.
pub fn spend_to_show(
    history: &SyncHistory,
    kept_apart: &[ProviderId],
    own_openrouter: bool,
    clock: &Arc<dyn Clock>,
) -> Vec<Spend> {
    let month = |at| day_key(clock.as_ref(), at).get(..7).map(str::to_owned);
    if month(history.written_at) != month(clock.now()) {
        return Vec::new();
    }
    let apart = |provider| kept_apart.contains(&provider);
    history
        .spend
        .iter()
        .filter(|row| match row.provider {
            ProviderId::GrokAll => !apart(ProviderId::Grok) && !apart(ProviderId::Grokbot),
            ProviderId::OpenRouter => !own_openrouter && !apart(ProviderId::OpenRouter),
            provider => !apart(provider),
        })
        .copied()
        .collect()
}

/// The Mac's days and their hours, those after `last` added to it. The Mac's
/// calendar can be a day ahead of the phone's, and the points of that day are
/// already part of the last reading.
fn up_to(last: Option<NaiveDate>, days: &[SyncDay]) -> BTreeMap<NaiveDate, (f64, [f64; 24])> {
    let mut kept = BTreeMap::new();
    for day in days {
        let date = last.map_or(day.date, |last| day.date.min(last));
        let (used, hours) = kept.entry(date).or_insert((0.0, [0.0; 24]));
        *used += day.used;
        for (sum, hour) in hours.iter_mut().zip(day.hours) {
            *sum += hour;
        }
    }
    kept
}

/// The phone's reading taken to be the Mac's figure, where the phone counts in
/// whole percents and the Mac in fractions: within one window, a figure less
/// than a point under the Mac's cannot be told apart from it, and counted as
/// lower, the next whole percent would book the fraction again. `None` for any
/// other reading.
fn raised_to(mac: &Reading, phone: &Reading) -> Option<Reading> {
    let just_under = |figure: f64, mac: f64| mac > figure && mac - figure < 1.0;
    let same_window = mac
        .resets_at
        .zip(phone.resets_at)
        .is_some_and(|(a, b)| (a - b).num_seconds().abs() <= SKEW_SECS);
    (same_window && just_under(phone.day_percent, mac.day_percent)).then(|| Reading {
        day_percent: mac.day_percent,
        hour_percent: phone.hour_percent.map(|figure| {
            mac.hour_percent
                .filter(|&mac| just_under(figure, mac))
                .unwrap_or(figure)
        }),
        ..*phone
    })
}

fn window_of(reading: &Reading) -> QuotaWindow {
    QuotaWindow {
        start: reading.window_starts_at,
        resets_at: reading.resets_at,
    }
}
