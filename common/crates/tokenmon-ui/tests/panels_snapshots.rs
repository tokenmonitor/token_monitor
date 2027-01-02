//! Offscreen snapshot tests: every panel state is rendered with Slint's
//! software renderer at 420 px wide and checked for sane geometry and
//! non-blank content. PNGs land in `target/panel-snapshots/` for eyeballing
//! (CI uploads them as artifacts).
//!
//! Slint platform state is per process, so all scenarios run sequentially in
//! one test on one thread.
#![allow(
    missing_docs,
    clippy::unwrap_used,
    clippy::too_many_lines,
    clippy::unnecessary_wraps,
    clippy::redundant_closure_for_method_calls,
    clippy::items_after_statements,
    clippy::many_single_char_names
)]

mod panels_common;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use panels_common::{at, ctx, daily, signed_out, status, week};
use slint::fontique_011::{fontique, shared_collection};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, Rgb8Pixel};
use tokenmon_core::usage::PaceHeadroom;
use tokenmon_core::{AppTheme, ProviderId, Srgb};
use tokenmon_provider_grok::shared_pool::{PoolProduct, PoolShare};
use tokenmon_ui::kit::breakdown::BreakdownItem;
use tokenmon_ui::panels::bridge::*;
use tokenmon_ui::panels::claude_chatgpt::*;
use tokenmon_ui::panels::common::*;
use tokenmon_ui::panels::gemini::{
    self, GeminiGroupInput, GeminiInput, GeminiSnapshotInput, GeminiWindowInput,
};
use tokenmon_ui::panels::grok::{self, GrokInput, GrokSnapshotInput, ProductInput};
use tokenmon_ui::panels::grokbot_cursor::*;
use tokenmon_ui::panels::insights::{ResetInput, ResetWindow, SpendInput, SplitInput, SplitPart};
use tokenmon_ui::panels::opencode_openrouter::*;
use tokenmon_ui::panels::overview::*;
use tokenmon_ui::panels::shared_pool::{
    PoolBuildInput, PoolInput, PoolTabInput, build_pool_build, build_pool_tab,
};
use tokenmon_ui::panels::switcher::{build_switcher, name_pool_tabs};
use tokenmon_ui::panels::ui;

/// Registers the bundled Inter fonts so text renders the same everywhere.
fn register_fonts() {
    let mut collection = shared_collection();
    for bytes in [
        &include_bytes!("fonts/Inter-Regular.ttf")[..],
        &include_bytes!("fonts/Inter-SemiBold.ttf")[..],
    ] {
        collection.register_fonts(fontique::Blob::new(Arc::new(bytes.to_vec())), None);
    }
}

thread_local! {
    /// The theme the scenario table currently renders with; dark snapshots
    /// are saved as `<name>_dark.png`.
    static THEME: std::cell::Cell<AppTheme> = const { std::cell::Cell::new(AppTheme::Light) };
}

/// Pins the font family of a panel window's `Typo` global and applies the
/// theme of the current pass.
macro_rules! font {
    ($w:expr) => {{
        $w.global::<ui::Typo>().set_family("Inter".into());
        tokenmon_ui::panels::bridge::apply_theme(&$w, THEME.get());
    }};
}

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

/// Renders `comp` at 420 wide, fitted to its content height; returns RGB bytes and height.
fn render<C: ComponentHandle>(
    comp: &C,
    last: &Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>,
    content_height: impl Fn(&C) -> f32,
) -> (Vec<Rgb8Pixel>, u32) {
    comp.show().unwrap();
    let win = last.borrow().clone().unwrap();
    win.set_size(PhysicalSize::new(420, 3000));
    slint::platform::update_timers_and_animations();
    let h = content_height(comp).ceil().max(1.0) as u32;
    win.set_size(PhysicalSize::new(420, h));
    let mut buf = vec![Rgb8Pixel::default(); (420 * h) as usize];
    win.draw_if_needed(|r| {
        r.render(&mut buf, 420);
    });
    (buf, h)
}

fn check_and_save(name: &str, buf: &[Rgb8Pixel], h: u32) {
    assert!((40..=1600).contains(&h), "{name}: implausible height {h}");
    let first = buf[0];
    let distinct = buf
        .iter()
        .filter(|p| (p.r, p.g, p.b) != (first.r, first.g, first.b))
        .count();
    assert!(
        distinct > 200,
        "{name}: render is blank ({distinct} differing pixels)"
    );
    let mut rgba = Vec::with_capacity(buf.len() * 4);
    for p in buf {
        rgba.extend_from_slice(&[p.r, p.g, p.b, 255]);
    }
    let pix =
        tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(420, h).unwrap()).unwrap();
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("panel-snapshots");
    std::fs::create_dir_all(&dir).unwrap();
    let suffix = if THEME.get().is_dark() { "_dark" } else { "" };
    pix.save_png(dir.join(format!("{name}{suffix}.png")))
        .unwrap();
}

/// `testGridEdgesMatchCardEdgesForEveryProviderCount`: the switcher grid's
/// outermost drawn pixels (row `grid_y`) coincide with a card's (row `card_y`).
fn assert_edges_match(buf: &[Rgb8Pixel], grid_y: usize, card_y: usize) {
    let bg = buf[0];
    let extent = |y: usize| {
        let row = &buf[y * 420..(y + 1) * 420];
        let differs = |p: &&Rgb8Pixel| (p.r, p.g, p.b) != (bg.r, bg.g, bg.b);
        let first = row.iter().position(|p| differs(&p)).unwrap();
        let last = row.iter().rposition(|p| differs(&p)).unwrap();
        (first, last)
    };
    assert_eq!(
        extent(grid_y),
        extent(card_y),
        "switcher grid and card edges differ"
    );
}

fn product(n: &str, p: f64) -> ProductInput {
    ProductInput {
        short_name: n.into(),
        percent: p,
        color: Srgb::rgb(0.2, 0.5, 0.9),
    }
}

fn breakdown_items() -> Vec<tokenmon_ui::kit::breakdown::BreakdownItem> {
    use tokenmon_ui::kit::breakdown::BreakdownItem;
    let item = |id: &str, label: &str, amount: f64, color: Srgb| BreakdownItem {
        id: id.into(),
        label: label.into(),
        color,
        amount,
        value_text: None,
    };
    vec![
        item("automation", "Routines", 30.0, Srgb::rgb(0.40, 0.56, 0.82)),
        item("user", "You", 25.0, Srgb::rgb(0.30, 0.35, 0.45)),
        item("agent", "Bot to Bot", 12.0, Srgb::rgb(0.42, 0.68, 0.70)),
        item("group", "Group chats", 4.0, Srgb::rgb(0.60, 0.52, 0.78)),
        item("other", "Other", 2.0, Srgb::rgb(0.62, 0.62, 0.64)),
    ]
}

fn erroring() -> ProviderStatus {
    ProviderStatus {
        last_error: Some("The network connection was lost.".into()),
        last_refreshed_at: Some(at(2026, 7, 15, 11, 50)),
        ..status()
    }
}

fn refreshing() -> ProviderStatus {
    ProviderStatus {
        is_refreshing: true,
        ..status()
    }
}

fn days() -> Option<DailyBudgetInput> {
    let mut d = daily(week([2.0, 5.0, 14.0, 20.0, 0.0, 9.0, 3.0]));
    d.pace = Some(PaceHeadroom {
        daily_budget: 100.0 / 7.0,
        earned: 30.0,
        period_consumed: 26.0,
        headroom_today: 4.0,
        resets_at: None,
    });
    Some(d)
}

fn win(w: &impl ComponentHandle, name: &str) {
    let _ = (w, name);
}

/// Renders every panel state twice, with the light and the dark palette.
#[test]
fn test_every_panel_state_renders_offscreen() {
    let last = Rc::new(RefCell::new(None));
    slint::platform::set_platform(Box::new(TestPlatform { last: last.clone() })).unwrap();
    register_fonts();
    for theme in [AppTheme::Light, AppTheme::Dark] {
        THEME.set(theme);
        render_all_states(&last);
    }
}

fn render_all_states(last: &Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>) {
    let c = ctx();
    let tabs = tab_rows(&build_switcher(
        &ProviderId::USAGE_PROVIDERS,
        ProviderId::Grok,
    ));
    let overview_tabs = tab_rows(&build_switcher(
        &ProviderId::USAGE_PROVIDERS,
        ProviderId::Overview,
    ));
    let mut count = 0;

    // Grok
    let gsnap = GrokSnapshotInput {
        pool_shares: None,
        saved_resets: None,
        used_percent: 36.0,
        resets_at: Some(at(2026, 7, 16, 20, 25)),
        breakdown_products: vec![product("Chat", 23.0), product("Build", 13.0)],
        week: days(),
    };
    let mut expired = signed_out();
    expired.has_auth_error = true;
    let grok_cases = [
        (
            "grok_signed_out",
            GrokInput {
                status: status(),
                is_signed_in: false,
                snapshot: None,
            },
        ),
        (
            "grok_session_expired",
            GrokInput {
                status: expired,
                is_signed_in: true,
                snapshot: None,
            },
        ),
        (
            "grok_loading",
            GrokInput {
                status: refreshing(),
                is_signed_in: true,
                snapshot: None,
            },
        ),
        (
            "grok_usage",
            GrokInput {
                status: status(),
                is_signed_in: true,
                snapshot: Some(gsnap.clone()),
            },
        ),
        (
            "grok_usage_stale",
            GrokInput {
                status: erroring(),
                is_signed_in: true,
                snapshot: Some(gsnap),
            },
        ),
    ];
    for (name, input) in grok_cases {
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Grok);
        font!(w);
        w.set_tabs(tabs.clone());
        apply_grok(&w.global::<ui::GrokVm>(), &grok::build(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        count += 1;
    }

    // Gemini: two groups, the first with a long model list that wraps to three lines.
    let window = |used: f64| {
        Some(GeminiWindowInput {
            used_percent: used,
            resets_at: Some(at(2026, 7, 16, 1, 0)),
        })
    };
    // Each group's weekly window as a chart: a window of Jul 13 to 19.
    let chart = |spent: [f64; 7]| {
        let mut input = daily(week(spent));
        input.accent = ProviderId::Gemini.panel_accent();
        for day in &mut input.days {
            day.date += chrono::Duration::days(4);
        }
        Some(input)
    };
    let gemini_input = GeminiInput {
        status: status(),
        snapshot: Some(GeminiSnapshotInput {
            groups: vec![
                GeminiGroupInput {
                    name: "Gemini Models".into(),
                    description: Some(
                        "Models within this group: Gemini 4 Neon, Gemini 4 Carbon, Gemini 4 Hydrogen, Orchestrator (Neon), Orchestrator (Carbon), Orchestrator (Argon)".into(),
                    ),
                    five_hour: window(0.0),
                    weekly: window(100.0),
                    untouched: false,
                    daily: chart([22., 18., 15., 0., 0., 0., 0.]),
                },
                GeminiGroupInput {
                    name: "Claude and GPT models".into(),
                    description: Some("Models within this group: Claude Opus 5.5, Claude Sonnet 5.5".into()),
                    five_hour: window(0.0),
                    weekly: window(100.0),
                    untouched: false,
                    daily: chart([4., 11., 6., 0., 0., 0., 0.]),
                },
            ],
        }),
    };
    {
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Gemini);
        font!(w);
        w.set_tabs(tabs.clone());
        apply_gemini(
            &w.global::<ui::GeminiVm>(),
            &gemini::build_gemini(&gemini_input, &c),
        );
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save("gemini_usage_long_models", &buf, h);
        // The wrapped model list must count toward the height: the last rows are
        // plain window background (card padding), not clipped card content.
        let bg = buf[0];
        let tail = &buf[buf.len() - 6 * 420..];
        assert!(
            tail.iter().all(|p| (p.r, p.g, p.b) == (bg.r, bg.g, bg.b)),
            "gemini panel is clipped at the bottom"
        );
        count += 1;
    }

    // Grokbot
    let bsnap = GrokbotSnapshotInput {
        pool_name: "Weekly".into(),
        used_percent: 42.0,
        has_included_allowance: true,
        resets_at: Some(at(2026, 7, 20, 0, 0)),
        breakdown: Some(breakdown_items()),
        daily: days(),
    };
    let bot_cases = [
        (
            "grokbot_signed_out",
            GrokbotInput {
                status: signed_out(),
                snapshot: None,
            },
        ),
        (
            "grokbot_loading",
            GrokbotInput {
                status: refreshing(),
                snapshot: None,
            },
        ),
        (
            "grokbot_usage",
            GrokbotInput {
                status: status(),
                snapshot: Some(bsnap.clone()),
            },
        ),
        (
            "grokbot_stale_signin_again",
            GrokbotInput {
                status: ProviderStatus {
                    needs_sign_in: true,
                    ..erroring()
                },
                snapshot: Some(bsnap),
            },
        ),
    ];
    for (name, input) in bot_cases {
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Grokbot);
        font!(w);
        w.set_tabs(tabs.clone());
        apply_grokbot(&w.global::<ui::GrokbotVm>(), &build_grokbot(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        count += 1;
    }

    // Cursor
    let csnap = CursorSnapshotInput {
        pool_cost: None,
        plan_name: "Grok Build Ultra".into(),
        pools: vec![
            CursorPoolInput {
                label: "Total".into(),
                used_percent: 55.0,
                resets_at: None,
            },
            CursorPoolInput {
                label: "Auto".into(),
                used_percent: 10.0,
                resets_at: None,
            },
        ],
        resets_at: Some(at(2026, 7, 31, 12, 0)),
        daily: days(),
        cost: Some(CursorCostInput {
            metered_cycle_usd: 62.02,
            cycle_tokens: 999_500,
            cycle_input_tokens: 5_000,
            cycle_output_tokens: 12_000_000,
        }),
    };
    let cursor_cases = [
        (
            "cursor_signed_out",
            CursorInput {
                status: signed_out(),
                snapshot: None,
            },
        ),
        (
            "cursor_usage",
            CursorInput {
                status: status(),
                snapshot: Some(csnap.clone()),
            },
        ),
        (
            "cursor_stale",
            CursorInput {
                status: erroring(),
                snapshot: Some(csnap),
            },
        ),
    ];
    for (name, input) in cursor_cases {
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Cursor);
        font!(w);
        w.set_tabs(tabs.clone());
        apply_cursor(&w.global::<ui::CursorVm>(), &build_cursor(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        count += 1;
    }

    // Claude
    let code = ClaudeCodeInput {
        month: CodeTotalsInput {
            tokens: 1_500_000,
            cost_usd: 12.5,
            has_unpriced: true,
        },
        all_time: CodeTotalsInput {
            tokens: 2_000_000_000,
            cost_usd: 1234.0,
            has_unpriced: false,
        },
        month_models: vec![CodeModelInput {
            name: "Opus 5.5".into(),
            is_unpriced: false,
            cost_usd: 10.0,
            share_percent: 80.0,
            hover: None,
        }],
        models_expanded: true,
    };
    let clsnap = ClaudeSnapshotInput {
        saved_resets: tokenmon_core::usage::SavedResets::new(2, None),
        pool_name: "Mixed".into(),
        five_hour: Some(WindowInput {
            label: None,
            used_percent: Some(12.0),
            resets_at: Some(at(2026, 7, 15, 16, 0)),
        }),
        seven_day: Some(WindowInput {
            label: None,
            used_percent: Some(60.0),
            resets_at: None,
        }),
        weekly_label: "Weekly · Opus".into(),
        weekly_resets_at: Some(at(2026, 7, 20, 0, 0)),
        daily: days(),
    };
    // A window of Jul 13 to 19, three days in and 17% over pace: the Forecast
    // pours the overspend into the last day, then the one before it.
    let mut example = daily(week([21., 19., 20., 0., 0., 0., 0.]));
    example.accent = ProviderId::Claude.panel_accent();
    for day in &mut example.days {
        day.date += chrono::Duration::days(4);
    }
    example.pace = Some(PaceHeadroom {
        daily_budget: 100.0 / 7.0,
        earned: 300.0 / 7.0,
        period_consumed: 60.0,
        headroom_today: 300.0 / 7.0 - 60.0,
        resets_at: Some(at(2026, 7, 20, 0, 0)),
    });
    let sample = ClaudeInput {
        status: status(),
        snapshot: Some(ClaudeSnapshotInput {
            daily: Some(example),
            ..clsnap.clone()
        }),
        code: None,
    };
    let window = ui::PanelWindow::new().unwrap();
    window.set_selected(ui::ProviderTab::Claude);
    font!(window);
    window.set_tabs(tab_rows(&build_switcher(
        &ProviderId::USAGE_PROVIDERS,
        ProviderId::Claude,
    )));
    apply_claude(&window.global::<ui::ClaudeVm>(), &build_claude(&sample, &c));
    let mut drawn = Vec::new();
    for (forecast, name) in [(false, "budget_usage"), (true, "budget_forecast")] {
        window.global::<ui::PanelChrome>().set_forecast(forecast);
        let (buf, h) = render(&window, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        drawn.push(buf);
        count += 1;
    }
    assert_ne!(drawn[0], drawn[1], "the two views differ");
    let clsnap_tall = clsnap.clone();
    let claude_cases = [
        (
            "claude_signed_out_with_code",
            ClaudeInput {
                status: signed_out(),
                snapshot: None,
                code: Some(code.clone()),
            },
        ),
        (
            "claude_loading",
            ClaudeInput {
                status: refreshing(),
                snapshot: None,
                code: None,
            },
        ),
        (
            "claude_usage",
            ClaudeInput {
                status: status(),
                snapshot: Some(clsnap.clone()),
                code: Some(code.clone()),
            },
        ),
        (
            "claude_stale",
            ClaudeInput {
                status: erroring(),
                snapshot: Some(clsnap),
                code: None,
            },
        ),
    ];
    for (name, input) in claude_cases {
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Claude);
        font!(w);
        w.set_tabs(tabs.clone());
        apply_claude(&w.global::<ui::ClaudeVm>(), &build_claude(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        count += 1;
    }

    // #87: a panel taller than the host's cap renders at the cap, scrollable,
    // with a scroll bar; an uncapped one has none.
    {
        let input = ClaudeInput {
            status: status(),
            snapshot: Some(clsnap_tall.clone()),
            code: None,
        };
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Claude);
        font!(w);
        w.set_tabs(tabs.clone());
        apply_claude(&w.global::<ui::ClaudeVm>(), &build_claude(&input, &c));
        let (_, full_h) = render(&w, last, |w| w.get_content_height());
        assert!(!w.get_clamped(), "uncapped panel must not scroll");
        w.set_panel_max_height(400.0);
        let (buf, h) = render(&w, last, |w| w.get_content_height().min(400.0));
        assert!(w.get_clamped(), "capped panel must scroll");
        assert_eq!(h, 400, "window height is the cap");
        assert!(full_h > 400, "content ({full_h}) is taller than the cap");
        assert!(
            w.get_content_height() > 400.0,
            "content height still reports the full height"
        );
        let bg = buf[0];
        let thumb = (4..396).any(|y| {
            let p = buf[y * 420 + 414];
            (p.r, p.g, p.b) != (bg.r, bg.g, bg.b)
        });
        assert!(thumb, "scroll bar is drawn while clamped");
        check_and_save("claude_usage_clamped", &buf, h);
        count += 1;
    }

    // ChatGPT
    let gpt = ChatGptSnapshotInput {
        daily: None,
        saved_resets: None,
        plan_name: "ChatGPT Plus".into(),
        pool_name: "Hourly".into(),
        primary: Some(WindowInput {
            label: None,
            used_percent: Some(100.0),
            resets_at: None,
        }),
        secondary: Some(WindowInput {
            label: Some("Weekly".into()),
            used_percent: Some(20.0),
            resets_at: Some(at(2026, 7, 20, 9, 30)),
        }),
        limit_reached: true,
        allowed: false,
    };
    for (name, input) in [
        (
            "chatgpt_signed_out",
            ChatGptInput {
                status: signed_out(),
                snapshot: None,
            },
        ),
        (
            "chatgpt_limit_reached_blocked",
            ChatGptInput {
                status: status(),
                snapshot: Some(gpt),
            },
        ),
    ] {
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Chatgpt);
        font!(w);
        w.set_tabs(tabs.clone());
        apply_chatgpt(&w.global::<ui::ChatGptVm>(), &build_chatgpt(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        count += 1;
    }

    // OpenCode
    let m = |n: &str, cost: f64, est: bool| OpenCodeModelInput {
        name: n.into(),
        cost_usd: cost,
        is_cost_estimated: est,
        is_cost_unpriced: false,
        percent_of_window: 50.0,
        color: PURPLE,
    };
    let ocsnap = OpenCodeSnapshotInput {
        pool_name: "Mixed".into(),
        windows: vec![
            OpenCodeWindowInput {
                kind: OpenCodeWindowKind::FiveHour,
                used_percent: 10.0,
                resets_at: Some(at(2026, 7, 15, 14, 5)),
            },
            OpenCodeWindowInput {
                kind: OpenCodeWindowKind::Weekly,
                used_percent: 30.0,
                resets_at: Some(at(2026, 7, 20, 0, 0)),
            },
            OpenCodeWindowInput {
                kind: OpenCodeWindowKind::Monthly,
                used_percent: 80.0,
                resets_at: Some(at(2026, 8, 18, 14, 24)),
            },
        ],
        is_estimated: true,
        daily: days(),
        models: vec![
            m("Kimi K2", 1.5, false),
            m("Qwen", 2.0, true),
            m("GLM", 1.0, false),
            m("X", 0.5, false),
        ],
        show_all_models: false,
        models_expanded: true,
        local_stats: Some(OpenCodeLocalStatsInput {
            monthly_usd: 3.0,
            tokens: 3_000,
            input_tokens: 1_000,
            output_tokens: 2_000,
        }),
    };
    for (name, input) in [
        (
            "opencode_signed_out",
            OpenCodeInput {
                status: signed_out(),
                snapshot: None,
            },
        ),
        (
            "opencode_usage",
            OpenCodeInput {
                status: status(),
                snapshot: Some(ocsnap.clone()),
            },
        ),
        (
            "opencode_error_needs_sign_in",
            OpenCodeInput {
                status: ProviderStatus {
                    needs_sign_in: true,
                    ..erroring()
                },
                snapshot: Some(ocsnap),
            },
        ),
    ] {
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Opencode);
        font!(w);
        w.set_tabs(tabs.clone());
        apply_opencode(&w.global::<ui::OpenCodeVm>(), &build_opencode(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        count += 1;
    }

    // OpenRouter
    let orsnap = OpenRouterSnapshotInput {
        budget_source: Some(BudgetSource::AccountCredits),
        budget_usd: Some(100.0),
        used_percent: Some(42.0),
        used_usd: 42.4,
        remaining_usd: Some(57.6),
        resets_at: None,
        account_used_usd: Some(42.4),
        key_usage_usd: 10.0,
        key_usage_daily_usd: 1.25,
        models: vec![OpenRouterModelInput {
            model_id: "z-ai/glm-5.3-flash".into(),
            is_revealed: true,
            cost_usd: 1.0,
            is_cost_estimated: true,
            percent_of_window: 100.0,
        }],
        show_all_models: false,
        daily: None,
    };
    let nolimit = OpenRouterSnapshotInput {
        budget_source: None,
        budget_usd: None,
        used_percent: None,
        remaining_usd: None,
        account_used_usd: None,
        ..orsnap.clone()
    };
    let base = |snapshot, status| OpenRouterInput {
        status,
        snapshot,
        key_draft: String::new(),
        is_replacing: false,
        auth_error: None,
    };
    for (name, input) in [
        (
            "openrouter_signed_out_key_entry",
            OpenRouterInput {
                auth_error: Some(
                    "That doesn't look like an OpenRouter key (expected sk-or-…).".into(),
                ),
                ..base(None, signed_out())
            },
        ),
        ("openrouter_usage", base(Some(orsnap.clone()), status())),
        ("openrouter_no_credit_limit", base(Some(nolimit), status())),
        (
            "openrouter_replacing_key",
            OpenRouterInput {
                is_replacing: true,
                key_draft: "sk-or-v1-x".into(),
                ..base(Some(orsnap), status())
            },
        ),
    ] {
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Openrouter);
        font!(w);
        w.set_tabs(tabs.clone());
        apply_openrouter(
            &w.global::<ui::OpenRouterVm>(),
            &build_openrouter(&input, &c),
        );
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        count += 1;
    }

    // Overview
    let mut hours = vec![Vec::new(); 24];
    hours[9] = vec![
        HourActivityInput {
            series: HourSeries::Claude,
            quota_percent: 2.0,
            tokens: Some(1_500_000),
        },
        HourActivityInput {
            series: HourSeries::Grok,
            quota_percent: 1.0,
            tokens: Some(500),
        },
    ];
    hours[14] = vec![HourActivityInput {
        series: HourSeries::OpenCodeGo,
        quota_percent: 3.0,
        tokens: None,
    }];
    let mut cards: Vec<OverviewCardInput> = ProviderId::USAGE_PROVIDERS
        .iter()
        .map(|p| OverviewCardInput {
            provider: *p,
            has_snapshot: false,
            percent: None,
            reset_at: None,
            signed_in: true,
            needs_sign_in: false,
            key_usage_usd: None,
            has_budget_source: false,
            remaining_usd: None,
            detail: tokenmon_ui::panels::overview::CardDetail::Single,
            shared_pool: false,
        })
        .collect();
    cards[0].has_snapshot = true;
    cards[0].percent = Some(36.0);
    cards[0].reset_at = Some(at(2026, 7, 16, 20, 25));
    cards[3].needs_sign_in = true;
    for (name, hrs, off) in [
        ("overview_populated", hours, 0),
        ("overview_empty_yesterday", vec![Vec::new(); 24], -1),
    ] {
        let input = OverviewInput {
            version: Some("1.10.1".into()),
            cards: cards.clone(),
            daily: OverviewDailyInput {
                day_offset: off,
                hours: hrs,
                earliest_day: None,
            },
            spend: Vec::new(),
            resets: Vec::new(),
        };
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Overview);
        font!(w);
        w.set_tabs(overview_tabs.clone());
        apply_overview(&w.global::<ui::OverviewVm>(), &build_overview(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        if name == "overview_populated" {
            // y = 150 is inside the first card under a two-row switcher;
            // each extra row of tabs (28 px) moves the cards down.
            let rows = (ProviderId::USAGE_PROVIDERS.len() + 1).div_ceil(4);
            assert_edges_match(&buf, 26, 150 + 28 * (rows - 2));
        }
        count += 1;
    }
    // The All tab with split cards, group rows, top providers and next resets.
    {
        use tokenmon_ui::panels::insights::{
            ResetInput, ResetWindow, SpendInput, SplitInput, SplitPart,
        };
        use tokenmon_ui::panels::overview::{CardDetail, CardGroup};
        let split = |parts: &[(&str, f64)]| {
            CardDetail::Split(SplitInput {
                parts: parts
                    .iter()
                    .map(|(label, weight)| SplitPart {
                        label: (*label).to_owned(),
                        weight: *weight,
                        color: None,
                    })
                    .collect(),
                estimated: true,
                of_pool: false,
            })
        };
        let group = |title: &str, used: f64| CardGroup {
            title: title.to_owned(),
            used_percent: used,
            resets_at: Some(at(2026, 7, 18, 9, 0)),
        };
        let mut compared = cards.clone();
        for card in &mut compared {
            card.needs_sign_in = false;
            card.has_snapshot = true;
            card.percent = Some(42.0);
            card.reset_at = Some(at(2026, 7, 16, 20, 25));
            card.detail = match card.provider {
                ProviderId::Claude => split(&[("Opus", 6.0), ("Sonnet", 3.0), ("Haiku", 1.0)]),
                ProviderId::OpenCode => split(&[
                    ("GLM", 5.0),
                    ("Kimi", 3.0),
                    ("Qwen", 2.0),
                    ("DeepSeek", 1.0),
                ]),
                ProviderId::Gemini => CardDetail::Groups(vec![
                    group("Gemini Models", 22.0),
                    group("Claude and GPT models", 61.0),
                ]),
                _ => CardDetail::Single,
            };
        }
        let spend = |provider, usd, estimated| SpendInput {
            provider,
            usd,
            estimated,
        };
        let reset = |provider, window, hours| ResetInput {
            provider,
            window,
            at: c.now + chrono::Duration::hours(hours),
        };
        let input = OverviewInput {
            version: Some("1.10.1".into()),
            cards: compared,
            daily: OverviewDailyInput {
                day_offset: 0,
                hours: vec![Vec::new(); 24],
                earliest_day: None,
            },
            spend: vec![
                spend(ProviderId::Claude, 96.4, true),
                spend(ProviderId::Cursor, 31.2, false),
                spend(ProviderId::OpenRouter, 18.4, false),
            ],
            resets: vec![
                reset(ProviderId::Claude, ResetWindow::FiveHour, 3),
                reset(ProviderId::ChatGpt, ResetWindow::Weekly, 50),
                reset(ProviderId::Grok, ResetWindow::Weekly, 90),
                reset(ProviderId::Cursor, ResetWindow::Monthly, 400),
            ],
        };
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Overview);
        font!(w);
        w.set_tabs(overview_tabs.clone());
        apply_overview(&w.global::<ui::OverviewVm>(), &build_overview(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save("overview_comparisons", &buf, h);
        count += 1;
    }
    count += render_shared_pool(last);
    win(&ui::PanelWindow::new().unwrap(), "unused");
    assert!(count == 39, "expected the full scenario table, ran {count}");
}
/// The panels of an account on one shared pool: the combined tab with and
/// without a split, Grok Chat, Grok Bot, Grok Build and the All tab. Every
/// figure is made up.
fn render_shared_pool(last: &Rc<RefCell<Option<Rc<MinimalSoftwareWindow>>>>) -> usize {
    let c = ctx();
    let visible = [
        ProviderId::GrokAll,
        ProviderId::Grok,
        ProviderId::Grokbot,
        ProviderId::Cursor,
        ProviderId::Claude,
    ];
    let tabs = |selected| tab_rows(&name_pool_tabs(build_switcher(&visible, selected), true));
    let resets_at = Some(at(2026, 7, 16, 20, 25));
    let cost = |usd, total: u64| CursorCostInput {
        metered_cycle_usd: usd,
        cycle_tokens: total,
        cycle_input_tokens: total / 30,
        cycle_output_tokens: total / 90,
    };
    let share = |product, percent| PoolShare { product, percent };
    let item = |label: &str, amount, color| BreakdownItem {
        id: label.into(),
        label: label.into(),
        color,
        amount,
        value_text: None,
    };
    let pool = PoolInput {
        used_percent: 48.0,
        resets_at,
        daily: days(),
    };
    let combined = PoolTabInput {
        tab: ProviderId::GrokAll,
        name: "Grok",
        status: status(),
        pool: Some(pool.clone()),
        grok_signed_in: true,
        grok_error: None,
        grok_loaded: true,
        chat_products: vec![product("Chat", 4.0), product("Imagine", 2.0)],
        saved_resets: None,
        shares: Some(vec![
            share(PoolProduct::Build, 14.0),
            share(PoolProduct::Chat, 7.0),
            share(PoolProduct::Bot, 27.0),
        ]),
        bot_items: vec![
            item("You", 15.0, Srgb::rgb(0.38, 0.42, 0.50)),
            item("Routines", 7.0, Srgb::rgb(0.40, 0.56, 0.82)),
            item("Bot to Bot", 5.0, Srgb::rgb(0.42, 0.68, 0.70)),
        ],
        build_cost: Some(cost(7.2, 9_400_000)),
        total_cost: Some(cost(18.4, 38_600_000)),
    };
    let chat = PoolTabInput {
        tab: ProviderId::Grok,
        name: "Grok Chat",
        ..combined.clone()
    };
    let unsplit = PoolTabInput {
        shares: None,
        ..combined.clone()
    };
    let signed_out_of_grok = PoolTabInput {
        grok_signed_in: false,
        chat_products: Vec::new(),
        ..unsplit.clone()
    };
    let mut count = 0;
    for (name, input) in [
        ("pool_grok_sign_in", signed_out_of_grok),
        ("pool_all_split", combined),
        ("pool_all", unsplit),
        ("pool_chat", chat),
    ] {
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Grok);
        font!(w);
        w.set_tabs(tabs(input.tab));
        apply_grok(&w.global::<ui::GrokVm>(), &build_pool_tab(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save(name, &buf, h);
        count += 1;
    }

    {
        let input = PoolBuildInput {
            name: "Grok Build",
            status: status(),
            pool: Some(pool.clone()),
            cost: Some(cost(7.2, 9_400_000)),
        };
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Cursor);
        font!(w);
        w.set_tabs(tabs(ProviderId::Cursor));
        apply_cursor(&w.global::<ui::CursorVm>(), &build_pool_build(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save("pool_build", &buf, h);
        count += 1;
    }

    {
        let input = GrokbotInput {
            status: status(),
            snapshot: Some(GrokbotSnapshotInput {
                pool_name: "Weekly".into(),
                used_percent: 48.0,
                has_included_allowance: true,
                resets_at,
                breakdown: Some(breakdown_items()),
                daily: days().map(|mut d| {
                    d.accent = ProviderId::Grokbot.panel_accent();
                    d
                }),
            }),
        };
        let mut panel = build_grokbot(&input, &c);
        panel.header.title = "Grok Bot".into();
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Grokbot);
        font!(w);
        w.set_tabs(tabs(ProviderId::Grokbot));
        apply_grokbot(&w.global::<ui::GrokbotVm>(), &panel);
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save("pool_bot", &buf, h);
        count += 1;
    }

    {
        let card = |provider, percent, detail| OverviewCardInput {
            provider,
            has_snapshot: true,
            percent: Some(percent),
            reset_at: resets_at,
            signed_in: true,
            needs_sign_in: false,
            key_usage_usd: None,
            has_budget_source: false,
            remaining_usd: None,
            detail,
            shared_pool: true,
        };
        let split = CardDetail::Split(SplitInput {
            parts: [
                (PoolProduct::Chat, 7.0),
                (PoolProduct::Bot, 27.0),
                (PoolProduct::Build, 14.0),
            ]
            .map(|(p, weight)| SplitPart {
                label: p.label().into(),
                weight,
                color: Some(p.color()),
            })
            .to_vec(),
            estimated: false,
            of_pool: false,
        });
        let activity = |series| HourActivityInput {
            series,
            quota_percent: 2.0,
            tokens: Some(1000),
        };
        let mut hours = vec![Vec::new(); 24];
        hours[9] = vec![activity(HourSeries::Grok)];
        hours[11] = vec![activity(HourSeries::Grok)];
        let input = OverviewInput {
            version: Some("1.10.1".into()),
            cards: vec![
                card(ProviderId::GrokAll, 48.0, split),
                card(ProviderId::Claude, 38.0, CardDetail::Single),
            ],
            daily: OverviewDailyInput {
                day_offset: 0,
                hours,
                earliest_day: None,
            },
            spend: vec![SpendInput {
                provider: ProviderId::GrokAll,
                usd: 18.4,
                estimated: false,
            }],
            resets: vec![ResetInput {
                provider: ProviderId::GrokAll,
                window: ResetWindow::Weekly,
                at: c.now + chrono::Duration::hours(97),
            }],
        };
        let w = ui::PanelWindow::new().unwrap();
        w.set_selected(ui::ProviderTab::Overview);
        font!(w);
        w.set_tabs(tabs(ProviderId::Overview));
        apply_overview(&w.global::<ui::OverviewVm>(), &build_overview(&input, &c));
        let (buf, h) = render(&w, last, |w| w.get_content_height());
        check_and_save("pool_overview", &buf, h);
        count += 1;
    }
    count
}
