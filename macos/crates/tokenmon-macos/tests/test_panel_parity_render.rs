//! Renders the Grok, Grokbot and Claude panels with the macOS style and data
//! at 2x like a Retina display. PNGs land in
//! `$PARITY_OUT` (default `target/tmp/panel-parity/`).
#![allow(
    missing_docs,
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize, Rgb8Pixel};
use tokenmon_core::usage::{Calendar, PaceHeadroom};
use tokenmon_core::{AppTheme, ProviderId, Srgb};
use tokenmon_macos::panel_style;
use tokenmon_ui::kit::breakdown::BreakdownItem;
use tokenmon_ui::panels::bridge::*;
use tokenmon_ui::panels::claude_chatgpt::*;
use tokenmon_ui::panels::common::*;
use tokenmon_ui::panels::grok::{self, GrokInput, GrokSnapshotInput, ProductInput};
use tokenmon_ui::panels::grokbot_cursor::*;
use tokenmon_ui::panels::overview::*;
use tokenmon_ui::panels::switcher::build_switcher;
use tokenmon_ui::panels::ui;

const SCALE: f32 = 2.0;

struct TestPlatform {
    last: Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>,
}

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        let w = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        *self.last.borrow_mut() = Some(w.clone());
        Ok(w)
    }
}

fn at(y: i32, m: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, h, mi, 0).unwrap()
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn status() -> ProviderStatus {
    ProviderStatus::default()
}

fn ctx() -> PanelContext<'static> {
    PanelContext {
        now: at(2026, 11, 29, 7, 22),
        calendar: Calendar::utc(),
    }
}

/// Seven days 2026-11-25..=12-01 (Wed..Tue); today is Sunday 11-29.
fn week(spent: [f64; 7]) -> Vec<DayInput> {
    (0..7)
        .map(|i| DayInput {
            date: if i < 6 {
                day(2026, 11, 25 + i as u32)
            } else {
                day(2026, 12, 1)
            },
            spent: spent[i],
            budget: 100.0 / 7.0,
            is_prior_window: false,
            is_over_budget: false,
            tokens: None,
        })
        .collect()
}

fn daily(provider: ProviderId, spent: [f64; 7], headroom: f64) -> DailyBudgetInput {
    DailyBudgetInput {
        days: week(spent),
        later_days: 0,
        accent: provider.panel_accent(),
        noun: AllowanceNoun::Weekly,
        pace: Some(PaceHeadroom {
            daily_budget: 100.0 / 7.0,
            earned: 40.0,
            period_consumed: 5.0,
            headroom_today: headroom,
            resets_at: None,
        }),
        footer_kind: FooterKind::Generic,
        show_live_footer: true,
        arrows: Some(WeekArrows {
            previous: true,
            next: false,
        }),
        fill_threshold: 0.005,
    }
}

fn item(id: &str, label: &str, amount: f64, color: Srgb) -> BreakdownItem {
    BreakdownItem {
        id: id.into(),
        label: label.into(),
        color,
        amount,
        value_text: None,
    }
}

fn render(w: &ui::PanelWindow, last: &Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>, name: &str) {
    w.show().unwrap();
    let win = last.borrow().clone().unwrap();
    win.dispatch_event(WindowEvent::ScaleFactorChanged {
        scale_factor: SCALE,
    });
    win.set_size(PhysicalSize::new(840, 6000));
    slint::platform::update_timers_and_animations();
    let h = (w.get_content_height() * SCALE).ceil() as u32;
    win.set_size(PhysicalSize::new(840, h));
    let mut buf = vec![Rgb8Pixel::default(); (840 * h) as usize];
    win.draw_if_needed(|r| {
        r.render(&mut buf, 840);
    });
    let mut rgba = Vec::with_capacity(buf.len() * 4);
    for p in &buf {
        rgba.extend_from_slice(&[p.r, p.g, p.b, 255]);
    }
    let pix =
        tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(840, h).unwrap()).unwrap();
    let dir = std::env::var_os("PARITY_OUT").map_or_else(
        || PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("panel-parity"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&dir).unwrap();
    pix.save_png(dir.join(format!("{name}.png"))).unwrap();
}

fn window(tab: ui::ProviderTab, selected: ProviderId, visible: &[ProviderId]) -> ui::PanelWindow {
    let w = ui::PanelWindow::new().unwrap();
    w.set_selected(tab);
    panel_style::apply(&w);
    apply_theme(&w, AppTheme::Dark);
    w.set_tabs(tab_rows(&build_switcher(visible, selected)));
    w.set_update_label("Update available".into());
    w
}

/// Renders the three provider panels at 2x in the dark palette.
#[test]
fn a_provider_panel_renders_at_2x_for_parity_review() {
    let last = Rc::new(RefCell::new(None));
    slint::platform::set_platform(Box::new(TestPlatform { last: last.clone() })).unwrap();
    let c = ctx();
    let visible = [ProviderId::Grok, ProviderId::Grokbot, ProviderId::Claude];

    let grok_snapshot = GrokSnapshotInput {
        pool_shares: None,
        saved_resets: None,
        used_percent: 22.0,
        resets_at: Some(at(2026, 12, 3, 11, 57)),
        breakdown_products: vec![
            ProductInput {
                short_name: "Chat".into(),
                percent: 11.0,
                color: Srgb::rgb(28.0 / 255.0, 97.0 / 255.0, 209.0 / 255.0),
            },
            ProductInput {
                short_name: "Voice".into(),
                percent: 11.0,
                color: Srgb::rgb(102.0 / 255.0, 140.0 / 255.0, 209.0 / 255.0),
            },
        ],
        week: Some(daily(
            ProviderId::Grok,
            [0.0, 7.0, 15.0, 0.0, 0.0, 0.0, 0.0],
            35.1,
        )),
    };
    let w = window(ui::ProviderTab::Grok, ProviderId::Grok, &visible);
    let input = GrokInput {
        status: status(),
        is_signed_in: true,
        snapshot: Some(grok_snapshot),
    };
    apply_grok(&w.global::<ui::GrokVm>(), &grok::build(&input, &c));
    render(&w, &last, "grok");

    let bot_snapshot = GrokbotSnapshotInput {
        pool_name: "Weekly".into(),
        used_percent: 37.0,
        has_included_allowance: true,
        resets_at: Some(at(2026, 12, 2, 12, 25)),
        breakdown: Some(vec![
            item("automation", "Routines", 15.0, Srgb::rgb(0.40, 0.56, 0.82)),
            item("user", "You", 13.0, Srgb::rgb(0.38, 0.42, 0.50)),
            item("agent", "Bot to Bot", 9.0, Srgb::rgb(0.42, 0.68, 0.70)),
        ]),
        daily: Some(daily(
            ProviderId::Grokbot,
            [3.0, 11.0, 21.0, 1.0, 0.0, 0.0, 0.0],
            34.9,
        )),
    };
    let w = window(ui::ProviderTab::Grokbot, ProviderId::Grokbot, &visible);
    let input = GrokbotInput {
        status: status(),
        snapshot: Some(bot_snapshot),
    };
    apply_grokbot(&w.global::<ui::GrokbotVm>(), &build_grokbot(&input, &c));
    render(&w, &last, "grokbot");

    let claude_snapshot = ClaudeSnapshotInput {
        saved_resets: tokenmon_core::usage::SavedResets::new(2, None),
        pool_name: "Mixed".into(),
        five_hour: Some(WindowInput {
            label: None,
            used_percent: Some(2.0),
            resets_at: Some(at(2026, 11, 29, 12, 19)),
        }),
        seven_day: Some(WindowInput {
            label: None,
            used_percent: Some(4.0),
            resets_at: Some(at(2026, 12, 6, 0, 59)),
        }),
        weekly_label: "Weekly".into(),
        weekly_resets_at: Some(at(2026, 12, 6, 0, 59)),
        daily: Some(daily(
            ProviderId::Claude,
            [4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            10.3,
        )),
    };
    let model = |name: &str, cost: f64, share: f64| CodeModelInput {
        name: name.into(),
        is_unpriced: false,
        cost_usd: cost,
        share_percent: share,
        hover: None,
    };
    let code = |expanded: bool| ClaudeCodeInput {
        month: CodeTotalsInput {
            tokens: 19_900_000_000,
            cost_usd: 4150.67,
            has_unpriced: false,
        },
        all_time: CodeTotalsInput {
            tokens: 30_800_000_000,
            cost_usd: 7261.62,
            has_unpriced: false,
        },
        month_models: vec![
            model("Opus 5.5", 2613.75, 63.0),
            model("Sonnet 5.5", 1431.26, 34.0),
            model("Fable 5.2", 105.40, 2.5),
            model("Haiku 5.5", 0.26, 0.1),
        ],
        models_expanded: expanded,
    };
    for (name, expanded) in [("claude", false), ("claude_models", true)] {
        let w = window(ui::ProviderTab::Claude, ProviderId::Claude, &visible);
        let input = ClaudeInput {
            status: status(),
            snapshot: Some(claude_snapshot.clone()),
            code: Some(code(expanded)),
        };
        apply_claude(&w.global::<ui::ClaudeVm>(), &build_claude(&input, &c));
        render(&w, &last, name);
    }

    let card = |provider: ProviderId, percent: f64, resets: DateTime<Utc>| OverviewCardInput {
        shared_pool: false,
        provider,
        has_snapshot: true,
        percent: Some(percent),
        reset_at: Some(resets),
        signed_in: true,
        needs_sign_in: false,
        key_usage_usd: None,
        has_budget_source: false,
        remaining_usd: None,
        detail: tokenmon_ui::panels::overview::CardDetail::Single,
    };
    let mut hours = vec![Vec::new(); 24];
    for (hour, percent) in [(0, 0.4), (3, 0.5), (4, 0.5), (6, 6.0), (7, 7.0)] {
        hours[hour] = vec![HourActivityInput {
            series: HourSeries::Claude,
            quota_percent: percent,
            tokens: None,
        }];
    }
    let overview = OverviewInput {
        version: Some("1.13.2".into()),
        cards: vec![
            card(ProviderId::Grok, 22.0, at(2026, 12, 3, 11, 57)),
            card(ProviderId::Grokbot, 37.0, at(2026, 12, 2, 12, 25)),
            card(ProviderId::Claude, 4.0, at(2026, 12, 6, 0, 59)),
        ],
        daily: OverviewDailyInput {
            day_offset: 0,
            hours,
            earliest_day: Some(day(2026, 11, 1)),
        },
        spend: Vec::new(),
        resets: Vec::new(),
    };
    let w = window(ui::ProviderTab::Overview, ProviderId::Overview, &visible);
    apply_overview(
        &w.global::<ui::OverviewVm>(),
        &build_overview(&overview, &c),
    );
    render(&w, &last, "all");

    // Stacked hours with a thin top segment, as in a real day: the stem keeps
    // its rounded top.
    let mut stacked = overview.daily.hours.clone();
    let act = |series, quota_percent| HourActivityInput {
        series,
        quota_percent,
        tokens: None,
    };
    stacked[9] = vec![act(HourSeries::Grok, 0.3), act(HourSeries::Claude, 3.0)];
    stacked[10] = vec![act(HourSeries::Grokbot, 0.2), act(HourSeries::Claude, 2.0)];
    let overview = OverviewInput {
        daily: OverviewDailyInput {
            hours: stacked,
            ..overview.daily
        },
        ..overview
    };
    apply_overview(
        &w.global::<ui::OverviewVm>(),
        &build_overview(&overview, &c),
    );
    render(&w, &last, "all_stacked");
}
