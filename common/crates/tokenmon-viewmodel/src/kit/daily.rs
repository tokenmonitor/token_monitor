//! Wording of the daily bar charts.

use chrono::{Datelike, NaiveDate};

/// Header range label: `October 13 – 19` within a month, else
/// `September 29 – Oct 5`.
///
/// # Examples
///
/// ```
/// use chrono::NaiveDate;
/// use tokenmon_viewmodel::kit::daily::range_label;
/// let d = |m, day| NaiveDate::from_ymd_opt(2025, m, day).unwrap();
/// assert_eq!(range_label(d(10, 13), d(10, 19)), "October 13 – 19");
/// assert_eq!(range_label(d(9, 29), d(10, 5)), "September 29 – Oct 5");
/// ```
pub fn range_label(first: NaiveDate, last: NaiveDate) -> String {
    let start = first.format("%B %-d");
    if first == last {
        return start.to_string();
    }
    if first.month() == last.month() && first.year() == last.year() {
        format!("{start} – {}", last.day())
    } else {
        format!("{start} – {}", last.format("%b %-d"))
    }
}
