//! The file the widget reads.

mod common;

use chrono::{FixedOffset, TimeDelta, TimeZone as _, Utc};
use common::{Phone, SECRET, fetchers, figures_of, sign_in};
use std::sync::Arc;
use tokenmon_core::{Clock, ManualClock};
use tokenmon_ios::snapshot::{
    self, Advice, CardFigures, FILE_NAME, PlanExtras, PlanFigures, TodayFigures, Verdict,
};
use tokenmon_ios::{Fetchers, Limit, Plan, PlanState, Tone};
use tokenmon_provider_claude::{ClaudeUsageResponse, ClaudeUsageWindow};

/// A refresh writes each plan's weekly figures and no credential.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_writes_figures_and_no_credential() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    assert_eq!(app.refresh().await.widget_error, None);
    let written = snapshot::read(phone.widget_dir()).expect("a snapshot");
    let claude = figures_of(&written, Plan::Claude);
    assert_eq!(claude.plan, "claude");
    assert_eq!(claude.label.as_deref(), Some("Weekly"));
    assert_eq!(claude.used_percent, Some(62.0));
    assert!(!figures_of(&written, Plan::ChatGpt).signed_in);
    let text = std::fs::read_to_string(phone.widget_dir().join(FILE_NAME)).expect("readable");
    assert!(!text.contains(SECRET));
    assert!(!text.contains("fixture-org"));
    drop(app);
}

/// Opening the app again leaves the last figures for the widget until a refresh
/// replaces them.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_does_not_blank_the_widget() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    let before = snapshot::read(phone.widget_dir());
    drop(app);
    let app = phone.open();
    app.dashboard();
    assert_eq!(snapshot::read(phone.widget_dir()), before);
    drop(app);
}

/// The widget decodes these names in Swift (`SharedSnapshot.swift`), so they
/// are a contract.
#[test]
fn the_snapshot_keeps_the_names_the_widget_reads() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let states = Plan::ALL.map(|plan| PlanState {
        plan,
        on: true,
        signed_in: true,
        email: Some("person@example.com".to_owned()),
        plan_name: None,
        limits: vec![Limit {
            label: "Weekly".to_owned(),
            used_percent: 62.0,
            resets_at: Some(2),
            caption: None,
            weekly: true,
            short: false,
        }],
        pool_title: None,
        breakdown: None,
        resets: None,
        updated_at: Some(1),
        error: None,
    });
    let extras = |s: &PlanState| PlanExtras {
        advice: snapshot::advice(s, None, 9),
        days: Vec::new(),
        pace: None,
    };
    let card = CardFigures {
        provider: "claude".to_owned(),
        title: "Claude".to_owned(),
        used: Some("62%".to_owned()),
        fraction: 0.62,
        resets_at: Some(2),
        window: None,
        left: None,
        updated_at: Some(1),
    };
    let today = TodayFigures {
        until: 9,
        ..TodayFigures::default()
    };
    snapshot::write(folder.path(), &states, vec![card], today, extras).expect("writable");
    let text = std::fs::read_to_string(folder.path().join(FILE_NAME)).expect("readable");
    let entry = |plan: &str| {
        format!(
            r#"{{"plan":"{plan}","signed_in":true,"off":false,"label":"Weekly","used_percent":62.0,"resets_at":2,"updated_at":1,"windows":[{{"label":"Weekly","used_percent":62.0,"resets_at":2,"five_hour":false}}],"used_up":null,"advice":{{"verdict":"go","left_percent":38.0,"note":null,"resets_at":null,"valid_until":2}},"days":[],"pace":null,"breakdown":null}}"#
        )
    };
    assert_eq!(
        text,
        format!(
            r#"{{"plans":[{},{},{}],"cards":[{{"provider":"claude","title":"Claude","used":"62%","fraction":0.62,"resets_at":2,"window":null,"left":null,"updated_at":1}}],"today":{{"until":9,"hours":[],"legend":[],"empty":null}}}}"#,
            entry("claude"),
            entry("chatgpt"),
            entry("grok")
        )
    );
}

fn limit(label: &str, used_percent: f64, resets_at: i64, weekly: bool) -> Limit {
    Limit {
        label: label.to_owned(),
        used_percent,
        resets_at: Some(resets_at),
        caption: None,
        weekly,
        short: !weekly,
    }
}

fn claude(limits: Vec<Limit>) -> PlanState {
    PlanState {
        plan: Plan::Claude,
        on: true,
        signed_in: true,
        email: None,
        plan_name: None,
        limits,
        pool_title: None,
        breakdown: None,
        resets: None,
        updated_at: Some(1),
        error: None,
    }
}

/// The two limits are the short window, then the weekly one.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_writes_the_short_and_weekly_windows() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    let written = snapshot::read(phone.widget_dir()).expect("a snapshot");
    let windows = &figures_of(&written, Plan::Claude).windows;
    let used: Vec<f64> = windows.iter().map(|w| w.used_percent).collect();
    assert_eq!(used, [42.0, 62.0]);
    let five_hour: Vec<bool> = windows.iter().map(|w| w.five_hour).collect();
    assert_eq!(five_hour, [true, false]);
    assert!(figures_of(&written, Plan::Claude).advice.is_some());
    assert_eq!(figures_of(&written, Plan::ChatGpt).advice, None);
    drop(app);
}

/// A used-up window is the one that stops the plan, and of several the one that
/// resets last, so the Lock Screen's line speaks of it.
#[test]
fn the_used_up_window_is_the_one_that_resets_last() {
    let cases = [
        ((5.0, 20), (100.0, 50), Some("Weekly")),
        ((100.0, 80), (100.0, 50), Some("5-Hour Window")),
        ((100.0, 20), (62.0, 50), Some("5-Hour Window")),
        ((42.0, 20), (62.0, 50), None),
    ];
    for ((short_used, short_reset), (week_used, week_reset), expected) in cases {
        let state = claude(vec![
            limit("5-Hour Window", short_used, short_reset, false),
            limit("Weekly", week_used, week_reset, true),
        ]);
        let used_up = PlanFigures::from(&state).used_up.map(|w| w.label);
        assert_eq!(used_up.as_deref(), expected, "{short_used} and {week_used}");
    }
}

/// A widget has two rows, so a plan's snapshot never carries a third window.
#[test]
fn a_plan_writes_no_more_than_two_windows() {
    let mut other = limit("Another", 10.0, 70, false);
    other.short = false;
    let state = claude(vec![
        limit("5-Hour Window", 42.0, 20, false),
        limit("Weekly", 62.0, 50, true),
        other,
    ]);
    let windows = PlanFigures::from(&state).windows;
    let labels: Vec<&str> = windows.iter().map(|w| w.label.as_str()).collect();
    assert_eq!(labels, ["5-Hour Window", "Weekly"]);
}

/// With room in the week and today's pace, keep going until the headline
/// window resets.
#[test]
fn a_plan_with_room_says_keep_going() {
    let state = claude(vec![limit("Weekly", 62.0, 50, true)]);
    let advice = snapshot::advice(&state, Some((Tone::Good, "fine")), 9).expect("advice");
    assert_eq!(
        advice,
        Advice {
            verdict: Verdict::Go,
            left_percent: Some(38.0),
            note: None,
            resets_at: None,
            valid_until: Some(50),
        }
    );
}

/// Little to spare today means going easy, with the pace line.
#[test]
fn a_warning_pace_says_go_easy() {
    let state = claude(vec![limit("Weekly", 62.0, 50, true)]);
    let advice = snapshot::advice(&state, Some((Tone::Warning, "careful")), 9).expect("advice");
    assert_eq!(advice.verdict, Verdict::Easy);
    assert_eq!(advice.note.as_deref(), Some("careful"));
}

/// Advice to go on ends a day after the figures were read, however far the
/// reset.
#[test]
fn advice_to_go_on_ends_a_day_after_the_reading() {
    let state = claude(vec![limit("Weekly", 62.0, 1_000_000, true)]);
    for today in [None, Some((Tone::Warning, "careful"))] {
        let advice = snapshot::advice(&state, today, 999_000).expect("advice");
        assert_eq!(advice.valid_until, Some(1 + 24 * 60 * 60), "{today:?}");
    }
}

/// A line about today's allowance does not outlive the day.
#[test]
fn go_easy_ends_at_midnight() {
    let state = claude(vec![limit("Weekly", 62.0, 1_000_000, true)]);
    let advice = snapshot::advice(&state, Some((Tone::Warning, "careful")), 9).expect("advice");
    assert_eq!(advice.valid_until, Some(9));
}

/// A used-up window means a break until the last used-up window resets, over
/// anything the pace says.
#[test]
fn a_used_up_window_says_take_a_break() {
    let state = claude(vec![
        limit("5-Hour Window", 100.0, 20, false),
        limit("Weekly", 101.0, 50, true),
    ]);
    let advice = snapshot::advice(&state, Some((Tone::Risk, "over")), 9).expect("advice");
    assert_eq!(advice.verdict, Verdict::Stop);
    assert_eq!((advice.resets_at, advice.valid_until), (Some(50), Some(50)));
    assert_eq!(advice.note, None);
}

/// Over today's pace means a break until tomorrow, with the pace line.
#[test]
fn a_day_over_pace_says_take_a_break_until_tomorrow() {
    let state = claude(vec![limit("Weekly", 62.0, 50, true)]);
    let advice = snapshot::advice(&state, Some((Tone::Risk, "over")), 9).expect("advice");
    assert_eq!(advice.verdict, Verdict::Stop);
    assert_eq!(advice.note.as_deref(), Some("over"));
    assert_eq!(advice.valid_until, Some(9));
}

/// A plan switched off, signed out or without figures gets no advice.
#[test]
fn a_plan_without_figures_gets_no_advice() {
    let full = claude(vec![limit("Weekly", 62.0, 50, true)]);
    for state in [
        PlanState {
            on: false,
            ..full.clone()
        },
        PlanState {
            signed_in: false,
            ..full.clone()
        },
        claude(Vec::new()),
    ] {
        assert_eq!(snapshot::advice(&state, None, 9), None, "{state:?}");
    }
}

/// The file an installed app wrote before these fields still reads.
#[test]
fn a_snapshot_without_the_newer_fields_is_read() {
    let folder = tempfile::tempdir().expect("a temporary folder");
    let old = r#"{"plans":[{"plan":"claude","signed_in":true,"label":"Weekly","used_percent":62.0,"resets_at":2,"updated_at":1}]}"#;
    std::fs::write(folder.path().join(FILE_NAME), old).expect("writable");
    let read = snapshot::read(folder.path()).expect("a snapshot");
    assert_eq!(read.plans[0].used_percent, Some(62.0));
    assert!(read.plans[0].windows.is_empty() && read.plans[0].advice.is_none());
}

/// The widgets list the providers that are signed in, with their week by day,
/// and a restart keeps both until a refresh.
#[tokio::test(flavor = "multi_thread")]
async fn a_refresh_writes_the_cards_and_the_week() {
    let phone = Phone::new();
    let app = phone.open();
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.save_open_router_key("sk-or-v1-fixture-key-value")
        .expect("a well-formed key");
    app.refresh().await;
    let written = snapshot::read(phone.widget_dir()).expect("a snapshot");
    let listed: Vec<&str> = written.cards.iter().map(|c| c.provider.as_str()).collect();
    assert_eq!(listed, ["claude", "openrouter"]);
    let shares: Vec<Option<&str>> = written.cards.iter().map(|c| c.used.as_deref()).collect();
    assert_eq!(shares, [Some("62%"), Some("25%")]);
    assert!(
        written.cards[1]
            .left
            .as_deref()
            .is_some_and(|l| l.starts_with('$'))
    );
    assert!(written.cards.iter().all(|c| c.updated_at.is_some()));
    assert_eq!(figures_of(&written, Plan::Claude).days.len(), 7);
    let pace = figures_of(&written, Plan::Claude)
        .pace
        .as_ref()
        .expect("a week has a pace line");
    assert_eq!(written.cards[1].window.as_deref(), Some("Weekly"));
    let today = written.today.as_ref().expect("today");
    assert_eq!(pace.until, today.until);
    assert_eq!(figures_of(&written, Plan::ChatGpt).days, []);
    drop(app);
    let app = phone.open();
    app.dashboard();
    let after = snapshot::read(phone.widget_dir()).expect("a snapshot");
    assert_eq!(after.cards, written.cards);
    drop(app);
}

/// The plans are written in the order of the settings, which the widgets list
/// them in and start on the first of.
#[tokio::test(flavor = "multi_thread")]
async fn the_plans_follow_the_settings_order() {
    let written = |app_folder_order: Option<&str>| {
        let phone = Phone::new();
        let folder = phone.data.as_ref().expect("the app's folder").path();
        if let Some(order) = app_folder_order {
            let settings = format!(r#"{{"providerOrder":{order}}}"#);
            std::fs::write(folder.join("settings.json"), settings).expect("settings are written");
        }
        let app = phone.open();
        app.dashboard();
        let snapshot = snapshot::read(phone.widget_dir()).expect("a snapshot");
        drop(app);
        snapshot
            .plans
            .into_iter()
            .map(|plan| plan.plan)
            .collect::<Vec<_>>()
    };
    assert_eq!(written(None), ["grok", "claude", "chatgpt"]);
    let chosen = written(Some(r#"["chatgpt","grok","claude"]"#));
    assert_eq!(chosen, ["chatgpt", "grok", "claude"]);
}

/// The widgets' days are the phone's: an evening west of UTC is still the same
/// day, and ends at that place's midnight.
#[tokio::test(flavor = "multi_thread")]
async fn the_day_is_the_phones_own() {
    // Wednesday 30 December, 18:36 at UTC-7; Thursday in UTC.
    let evening = Utc
        .with_ymd_and_hms(2026, 12, 31, 1, 36, 0)
        .single()
        .expect("a valid date");
    let west = FixedOffset::west_opt(7 * 3600).expect("a valid offset");
    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(evening).with_offset(west));
    let claude = Fetchers {
        claude: Arc::new(move |_| {
            Box::pin(async move {
                let week = ClaudeUsageWindow {
                    used_percent: 30.0,
                    resets_at: Some(evening + TimeDelta::days(2)),
                    scope_name: None,
                };
                let response = ClaudeUsageResponse {
                    five_hour: None,
                    seven_day: Some(week),
                    saved_resets: None,
                };
                Ok((response, evening))
            })
        }),
        ..fetchers()
    };
    let phone = Phone::new();
    let app = phone.open_at(&clock, claude);
    sign_in(&app.sign_in(Plan::Claude), Plan::Claude);
    app.refresh().await;
    let written = snapshot::read(phone.widget_dir()).expect("a snapshot");
    let days = &figures_of(&written, Plan::Claude).days;
    let today = days.iter().rfind(|d| !d.future).expect("a day so far");
    assert_eq!(today.weekday, "We", "{days:?}");
    let midnight = Utc
        .with_ymd_and_hms(2026, 12, 31, 7, 0, 0)
        .single()
        .expect("a valid date");
    assert_eq!(written.today.map(|t| t.until), Some(midnight.timestamp()));
    drop(app);
}
