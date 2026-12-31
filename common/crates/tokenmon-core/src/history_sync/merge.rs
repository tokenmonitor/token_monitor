//! Joining the Mac's history to the phone's own.
//!
//! Both read the same counters. The phone takes the Mac's days and hours up to
//! the Mac's last reading, then counts on from that reading with its own later
//! ones, as the desktop's stores count. Nothing is added twice.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::NaiveDate;

use super::file::{ProviderHistory, Reading};
use super::key::AccountCode;
use crate::clock::Clock;
use crate::storage::{DailyQuotaDeltaStore, HourlyDeltaActivityStore, QuotaWindow, day_key};

/// What the phone holds of a provider it is signed in to.
#[derive(Debug, Clone, Copy)]
pub struct PhoneHistory<'a> {
    /// The signed-in account, where the provider names it.
    pub account: Option<AccountCode>,
    /// The points its own store counted on each day.
    pub days: &'a BTreeMap<NaiveDate, f64>,
    /// Its own readings, oldest first.
    pub readings: &'a [Reading],
}

/// Why the two histories are not joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptApart {
    /// One side does not know which account it has.
    UnknownAccount,
    /// The Mac uses another account.
    OtherAccount,
}

/// The days and hours to draw, in percentage points.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Merged {
    /// Each day's total.
    pub days: BTreeMap<NaiveDate, f64>,
    /// Each day's hours, where any are known.
    pub hours: BTreeMap<NaiveDate, [f64; 24]>,
}

/// The Mac's history of a provider joined to the phone's. `phone` is `None`
/// for a provider the phone is not signed in to, which gives the Mac's alone.
///
/// Days before the Mac's first stay the phone's. `period_days` is the length
/// of the window the day counter follows.
///
/// # Errors
/// [`KeptApart`] unless both sides name the same account.
pub fn merge(
    mac: &ProviderHistory,
    phone: Option<PhoneHistory<'_>>,
    period_days: i64,
    clock: &Arc<dyn Clock>,
) -> Result<Merged, KeptApart> {
    if let Some(phone) = &phone {
        let (Some(theirs), Some(ours)) = (mac.account, phone.account) else {
            return Err(KeptApart::UnknownAccount);
        };
        if theirs != ours {
            return Err(KeptApart::OtherAccount);
        }
    }
    let date_of = |key: &str| key.parse::<NaiveDate>().ok();
    let last_key = day_key(clock.as_ref(), mac.last.at);
    let last_date = date_of(&last_key);
    let mac_days = mac.days.iter().filter(|d| Some(d.date) <= last_date);
    let first = mac_days.clone().map(|d| d.date).min().or(last_date);

    let mut days = DailyQuotaDeltaStore::seeded(
        Arc::clone(clock),
        mac_days
            .clone()
            .map(|d| (d.date.to_string(), d.used))
            .collect(),
        mac.last.day_percent,
        mac.last.resets_at,
    );
    let mut merged = Merged {
        days: BTreeMap::new(),
        hours: mac_days.clone().map(|d| (d.date, d.hours)).collect(),
    };
    let weights = last_date
        .and_then(|date| merged.hours.get(&date).copied())
        .unwrap_or([0.0; 24]);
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
    for reading in later {
        let window = reading.resets_at.map(|resets_at| QuotaWindow {
            start: None,
            resets_at: Some(resets_at),
        });
        days.record(reading.day_percent, reading.at, window, period_days);
        if let Some(percent) = reading.hour_percent {
            hours.record(percent, reading.at);
            if let Some(date) = date_of(hours.day_key()) {
                merged.hours.insert(date, hours.hour_weights());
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
