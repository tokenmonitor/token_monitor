//! The phone's threshold alert: the desktop's rule over the figures it holds.

mod common;

use std::sync::Arc;

use common::{Phone, fetchers, reset_at, sign_in};
use tokenmon_core::{Clock, SystemClock};
use tokenmon_ios::{Fetchers, Plan, TokenMon};
use tokenmon_provider_claude::{ClaudeUsageResponse, ClaudeUsageWindow};

/// Claude with 72% of the five-hour window and 12% of the week used.
fn busy() -> Fetchers {
    Fetchers {
        claude: Arc::new(|_| {
            Box::pin(async {
                let window = |used_percent| ClaudeUsageWindow {
                    used_percent,
                    resets_at: Some(reset_at()),
                    scope_name: None,
                };
                let response = ClaudeUsageResponse {
                    five_hour: Some(window(72.0)),
                    seven_day: Some(window(12.0)),
                    saved_resets: None,
                };
                Ok((response, SystemClock.now()))
            })
        }),
        ..fetchers()
    }
}

async fn signed_in(phone: &Phone) -> Arc<TokenMon> {
    let app = phone.open_with(busy());
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    app
}

/// The switch is off until turned on, at the desktop's default share.
#[tokio::test(flavor = "multi_thread")]
async fn alerts_start_off_at_the_default() {
    let app = Phone::new().open();
    let settings = app.alert_settings();
    assert!(!settings.enabled);
    assert_eq!(
        (settings.percent, settings.lowest, settings.highest),
        (80, 50, 99)
    );
}

/// The five-hour window crossing the threshold raises one alert, as on the
/// desktop, kept across a restart; the switch off raises none.
#[tokio::test(flavor = "multi_thread")]
async fn a_crossed_threshold_alerts_once() {
    let phone = Phone::new();
    let app = signed_in(&phone).await;
    app.set_alert_percent(70);
    assert_eq!(app.due_alerts(), []);
    app.set_alerts_enabled(true);
    let due = app.due_alerts();
    assert_eq!(due.len(), 1, "{due:?}");
    assert_eq!(due[0].id, "claude-usage-threshold-70");
    assert!(due[0].body.contains("72%"), "{}", due[0].body);
    assert_eq!(app.due_alerts(), []);
    drop(app);
    let app = phone.open_with(busy());
    app.refresh().await;
    assert_eq!(app.due_alerts(), []);
}

/// Below the threshold nothing is due.
#[tokio::test(flavor = "multi_thread")]
async fn a_share_below_the_threshold_is_quiet() {
    let app = signed_in(&Phone::new()).await;
    app.set_alerts_enabled(true);
    assert_eq!(app.due_alerts(), []);
}
