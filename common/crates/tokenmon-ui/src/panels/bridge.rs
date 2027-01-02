//! Copies plain-Rust panel view models into the generated Slint components.
//!
//! Kept mechanical on purpose: no strings or numbers are decided here.

use slint::{Color, ModelRc, SharedString, VecModel};
use tokenmon_core::usage::UsageSource;
use tokenmon_core::{AppTheme, ProviderId, Srgb};

use super::claude_chatgpt::{ChatGptUsage, ClaudePanelVm, ClaudeUsage};
use super::common::{
    DailyBudgetVm, DayBarVm, FooterTone, FooterVm, HeaderVm, HoverCardVm, HoverTotalVm, HoverVm,
    MetricGridVm, ModelsCardVm, PanelVm, PourTone, TrackVm, UpdatePillVm, geometry,
};
use super::gemini::GeminiUsage;
use super::grok::GrokUsage;
use super::grokbot_cursor::{CursorUsage, GrokbotUsage};
use super::opencode_openrouter::{OpenCodeUsage, OpenRouterPanelVm};
use super::overview::OverviewPanelVm;
use super::shared_pool::PoolSplitVm;
use super::switcher::RowVm;
use super::ui;
use crate::kit::breakdown::BreakdownCardVm;
use crate::kit::segments::SegmentSpec;

fn color(c: Srgb) -> Color {
    let (r, g, b) = c.to_rgb8();
    Color::from_argb_u8((c.alpha.clamp(0.0, 1.0) * 255.0).round() as u8, r, g, b)
}

fn text(s: &str) -> SharedString {
    SharedString::from(s)
}

/// Section headers are drawn uppercased (`PanelSectionHeader`).
fn upper(s: &str) -> SharedString {
    SharedString::from(s.to_uppercase())
}

fn opt(s: Option<&str>) -> SharedString {
    SharedString::from(s.unwrap_or(""))
}

/// Like [`opt`], for English message ids the view models keep as
/// `tr_noop!` literals: the text is translated here, where it is shown.
fn opt_tr(s: Option<&str>) -> SharedString {
    SharedString::from(s.map_or_else(String::new, |m| tokenmon_core::i18n::tr(m).into_owned()))
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn header(h: &HeaderVm) -> ui::HeaderData {
    ui::HeaderData {
        logo_key: opt(h.provider.logo_asset_key()),
        title: text(&h.title),
        meta: opt(h.meta.as_deref()),
        accent: color(h.provider.accent()),
    }
}

fn track(t: &TrackVm) -> ui::TrackData {
    ui::TrackData {
        label: text(&t.label),
        show_label: t.show_label,
        percent: (t.fraction * 100.0) as f32,
        color: color(t.color),
        caption: opt(t.caption.as_deref()),
        caption_warning: t.caption_is_warning,
    }
}

fn tracks(v: &[TrackVm]) -> ModelRc<ui::TrackData> {
    model(v.iter().map(track).collect())
}

/// The Usage Breakdown card; `present` is false (and the rest empty) when the
/// card is hidden.
fn breakdown(card: Option<&BreakdownCardVm>) -> ui::BreakdownData {
    let Some(card) = card else {
        return ui::BreakdownData {
            present: false,
            segments: model(Vec::new()),
            rows: model(Vec::new()),
            chips_height: 0.0,
        };
    };
    ui::BreakdownData {
        present: true,
        segments: model(card.segments.iter().map(segment).collect()),
        rows: chip_rows(card),
        chips_height: card.chips_height as f32,
    }
}

/// The legend chips grouped by the row they were placed on.
fn chip_rows(card: &BreakdownCardVm) -> ModelRc<ui::BreakdownRowData> {
    model(
        (0..card.rows)
            .map(|row| ui::BreakdownRowData {
                chips: model(
                    card.chips
                        .iter()
                        .filter(|c| c.row == row)
                        .map(|c| ui::BreakdownChipData {
                            name: text(&c.name),
                            value: text(&c.value_text),
                            color: color(c.color),
                        })
                        .collect(),
                ),
            })
            .collect(),
    )
}

fn metrics(g: &MetricGridVm) -> ModelRc<ui::MetricItem> {
    model(
        g.stats
            .iter()
            .map(|m| ui::MetricItem {
                title: text(&m.title),
                value: text(&m.value),
                spoken_title: text(&g.spoken_title(m)),
            })
            .collect(),
    )
}

/// The grid's "This PC" tag; empty for account figures.
fn metrics_tag(g: Option<&MetricGridVm>) -> SharedString {
    opt(g.and_then(MetricGridVm::tag).as_deref())
}

/// A grid with no cells, for panels that have no stats yet.
fn no_metrics() -> MetricGridVm {
    MetricGridVm::new(UsageSource::Account, Vec::new())
}

/// Label/value rows as a Slint model.
fn rows(pairs: &[(String, String)]) -> ModelRc<ui::LabelValue> {
    model(
        pairs
            .iter()
            .map(|(l, v)| ui::LabelValue {
                label: text(l),
                value: text(v),
            })
            .collect(),
    )
}

/// The shared hover label content (Slint `HoverCardData`).
fn hover_card(c: &HoverCardVm) -> ui::HoverCardData {
    ui::HoverCardData {
        title: text(&c.title),
        caption: opt(c.caption.as_deref()),
        total: opt(c.total.as_ref().map(|t| t.text.as_str())),
        unit: text(&c.total.as_ref().map(HoverTotalVm::unit).unwrap_or_default()),
        value: opt(c.value.as_deref()),
        rows: rows(&c.rows),
        extra_rows: rows(&c.extra_rows),
        note: opt(c.note.as_deref()),
        verdict: opt(c.verdict.as_deref()),
    }
}

/// A day's hover as the shared card: title and usage line, then the token
/// block (total, value, breakdown) and the top models.
fn day_hover(h: &HoverVm) -> HoverCardVm {
    let tokens = h.tokens.as_ref();
    HoverCardVm {
        title: h.title.clone(),
        caption: h.usage_line.clone(),
        total: tokens.map(|t| HoverTotalVm {
            text: t.total_text.clone(),
            source: t.source,
        }),
        value: tokens.and_then(|t| t.cost_text.clone()),
        rows: tokens.map(|t| t.rows.clone()).unwrap_or_default(),
        extra_rows: tokens.map(|t| t.models.clone()).unwrap_or_default(),
        note: None,
        verdict: None,
    }
}

/// Kit `DayBar` for one rendered column: the percent is recovered from the
/// fill height (`min(68, max(6, 68 * pct / 100))` is its own inverse).
fn day_bar(b: &DayBarVm) -> ui::DayBar {
    let percent = |height: f64| (height / geometry::STEM_HEIGHT * 100.0) as f32;
    let poured = b.poured.as_ref();
    let ahead = b.ahead.as_ref();
    ui::DayBar {
        fill_percent: percent(b.fill_height),
        show_fill: b.fill_height > 0.0,
        prior_window: b.fill_opacity < 1.0,
        future: b.future,
        poured_fill_percent: poured.map_or(0.0, |p| percent(p.fill_height)),
        poured_show_fill: poured.is_some_and(|p| p.fill_height > 0.0),
        poured_label: poured.map_or_else(SharedString::new, |p| text(&p.value_label)),
        poured_today: poured.is_some_and(|p| p.today),
        poured_tone: poured.map_or(-1, |p| match p.tone {
            PourTone::Free => 0,
            PourTone::Partial => 1,
            PourTone::Empty => 2,
        }),
        poured_hover: poured.map_or_else(ui::HoverCardData::default, |p| {
            hover_card(&day_hover(&p.hover))
        }),
        ahead: ahead.map_or(-1, |a| match a.covered {
            None => 0,
            Some(true) => 1,
            Some(false) => 2,
        }),
        ahead_hover: ahead.map_or_else(ui::HoverCardData::default, |a| {
            hover_card(&day_hover(&a.hover))
        }),
        label_percent: text(&b.value_label),
        label_weekday: text(&b.weekday),
        hover: hover_card(&day_hover(&b.hover)),
    }
}

fn models(m: Option<&ModelsCardVm>) -> ui::ModelsData {
    let Some(m) = m else {
        return ui::ModelsData {
            present: false,
            title: SharedString::new(),
            collapsible: false,
            expanded: false,
            toggle: SharedString::new(),
            source_tag: SharedString::new(),
            spoken_title: SharedString::new(),
            rows: model(Vec::new()),
        };
    };
    ui::ModelsData {
        present: true,
        title: upper(&m.title),
        collapsible: m.collapsible,
        expanded: m.expanded,
        toggle: opt_tr(m.toggle_label),
        source_tag: opt(m.source.tag().as_deref()),
        spoken_title: text(&m.spoken_title()),
        rows: model(
            m.rows
                .iter()
                .map(|r| ui::ModelRowData {
                    name: text(&r.name),
                    cost: text(&r.cost_text),
                    tag: opt(r.tag.as_deref()),
                    share: r.share_fraction as f32,
                    color: color(r.color),
                    hover: hover_card(&r.hover.clone().unwrap_or_default()),
                    logo: r.logo.map_or_else(SharedString::new, SharedString::from),
                })
                .collect(),
        ),
    }
}

fn daily(d: Option<&DailyBudgetVm>) -> ui::DailyData {
    let Some(d) = d else {
        return ui::DailyData {
            present: false,
            title: SharedString::new(),
            subtitle: SharedString::new(),
            allowance: SharedString::new(),
            range: SharedString::new(),
            can_forecast: false,
            footer_tone: -1,
            has_nav: false,
            can_previous: false,
            can_next: false,
            accent: Color::default(),
            bars: model(Vec::new()),
            footer: SharedString::new(),
        };
    };
    ui::DailyData {
        present: true,
        title: upper(&d.title),
        subtitle: opt(d.subtitle.as_deref()),
        allowance: opt(d.allowance_text.as_deref()),
        range: text(&d.range_label),
        can_forecast: d.can_forecast,
        footer_tone: d.footer_tone.map_or(-1, |tone| match tone {
            FooterTone::Good => 0,
            FooterTone::Warning => 1,
            FooterTone::Risk => 2,
        }),
        has_nav: d.arrows.is_some(),
        can_previous: d.arrows.is_some_and(|a| a.previous),
        can_next: d.arrows.is_some_and(|a| a.next),
        accent: d.bars.first().map_or(Color::default(), |b| color(b.color)),
        bars: model(d.bars.iter().map(day_bar).collect()),
        footer: opt(d.footer.as_deref()),
    }
}

fn footer(f: &FooterVm, error_text: Option<&str>) -> ui::FooterData {
    ui::FooterData {
        stale_message: opt(f.stale.as_ref().map(|s| s.message.as_str())),
        stale_age: opt(f.stale.as_ref().and_then(|s| s.age_line.as_deref())),
        sign_in_again: opt(f.sign_in_again.as_ref().map(|a| a.label.as_str())),
        error_text: opt(error_text),
        sign_out_confirm: opt(f.sign_out.as_ref().map(|s| s.confirm_text.as_str())),
        pill_label: opt_tr(f.saved_resets.as_ref().map(|s| s.label)),
        pill_value: opt(f.saved_resets.as_ref().map(|s| s.count_text.as_str())),
        pill_help: opt(f.saved_resets.as_ref().map(|s| s.help.as_str())),
        pill_tint: f
            .saved_resets
            .as_ref()
            .map_or(Color::default(), |s| color(s.accent)),
    }
}

/// Fills the panel window's "Update available" pill; `None` hides it.
pub fn apply_update_pill(w: &ui::PanelWindow, pill: Option<&UpdatePillVm>) {
    w.set_update_label(opt_tr(pill.map(|p| p.label)));
    w.set_update_help(opt(pill.map(|p| p.help.as_str())));
    w.set_update_status(opt(pill.and_then(|p| p.status.as_deref())));
    w.set_update_enabled(pill.is_some_and(|p| p.enabled));
}

fn frame_text<U>(p: &PanelVm<U>) -> (SharedString, SharedString) {
    (
        opt(p.message.as_deref()),
        opt(p.sign_in.as_ref().map(|a| a.label.as_str())),
    )
}

/// Renders the panel with the light or dark palette (`Theme.dark`).
pub fn apply_theme(w: &ui::PanelWindow, theme: AppTheme) {
    use slint::ComponentHandle;
    w.global::<ui::Theme>().set_dark(theme.is_dark());
}

/// Converts switcher rows to Slint data.
pub fn tab_rows(rows: &[RowVm]) -> ModelRc<ui::TabRowData> {
    model(
        rows.iter()
            .map(|r| ui::TabRowData {
                top_divider: r.top_divider,
                cells: model(
                    r.cells
                        .iter()
                        .map(|c| ui::TabData {
                            label: opt_tr(c.tab.as_ref().map(|t| t.label)),
                            logo_key: opt(c.tab.as_ref().and_then(|t| t.logo)),
                            selected: c.tab.as_ref().is_some_and(|t| t.selected),
                            present: c.tab.is_some(),
                            divider: c.leading_divider,
                        })
                        .collect(),
                ),
            })
            .collect(),
    )
}

/// The body of the one panel window that shows `provider`.
pub fn provider_tab(provider: ProviderId) -> ui::ProviderTab {
    match provider {
        ProviderId::Overview => ui::ProviderTab::Overview,
        ProviderId::Grok | ProviderId::GrokAll => ui::ProviderTab::Grok,
        ProviderId::Grokbot => ui::ProviderTab::Grokbot,
        ProviderId::Cursor => ui::ProviderTab::Cursor,
        ProviderId::Claude => ui::ProviderTab::Claude,
        ProviderId::ChatGpt => ui::ProviderTab::Chatgpt,
        ProviderId::OpenCode => ui::ProviderTab::Opencode,
        ProviderId::OpenRouter => ui::ProviderTab::Openrouter,
        ProviderId::Gemini => ui::ProviderTab::Gemini,
    }
}

fn pool_split(split: Option<&PoolSplitVm>) -> ui::PoolSplitData {
    let segments = split.map(|s| s.segments.as_slice()).unwrap_or_default();
    let groups = split.map(|s| s.groups.as_slice()).unwrap_or_default();
    ui::PoolSplitData {
        present: split.is_some(),
        segments: model(segments.iter().map(segment).collect()),
        groups: model(
            groups
                .iter()
                .map(|g| ui::SplitProductData {
                    color: color(g.color),
                    title: text(g.title),
                    value: text(&g.value_text),
                    items: model(
                        g.items
                            .iter()
                            .map(|i| ui::SplitItemData {
                                color: color(i.color),
                                text: text(&i.text),
                            })
                            .collect(),
                    ),
                })
                .collect(),
        ),
    }
}

fn segment(s: &SegmentSpec) -> ui::BarSegment {
    ui::BarSegment {
        width: s.width as f32,
        color: color(s.color),
        remainder: s.remainder,
    }
}

/// Fills a [`ui::GrokVm`].
pub fn apply_grok(w: &ui::GrokVm<'_>, p: &PanelVm<GrokUsage>) {
    let (message, button) = frame_text(p);
    w.set_header(header(&p.header));
    w.set_has_usage(p.usage.is_some());
    w.set_message(message);
    w.set_button(button);
    // Without figures, the frame's button says whose session it opens.
    w.set_pooled(p.usage.as_ref().map_or_else(
        || {
            p.sign_in
                .as_ref()
                .is_some_and(|a| a.provider == ProviderId::Cursor)
        },
        |u| u.pooled,
    ));
    if let Some(u) = &p.usage {
        w.set_split(pool_split(u.split.as_ref()));
        let prompt = u.grok_sign_in.as_ref();
        w.set_grok_message(opt(prompt.map(|p| p.message.as_str())));
        w.set_grok_button(opt(prompt.map(|p| p.action.label.as_str())));
        w.set_grok_note(opt(u.grok_note.as_deref()));
        w.set_has_metrics(u.metrics.is_some());
        w.set_metrics(metrics(u.metrics.as_ref().unwrap_or(&no_metrics())));
        w.set_pool_title(upper(&u.pool_title));
        w.set_pool_used(text(&u.pool_used_text));
        w.set_tracks(model(vec![track(&u.track)]));
        w.set_breakdown(breakdown(u.breakdown.as_ref()));
        w.set_daily(daily(u.daily.as_ref()));
        w.set_footer(footer(&u.footer, None));
    }
}

/// Fills a [`ui::GrokbotVm`].
pub fn apply_grokbot(w: &ui::GrokbotVm<'_>, p: &PanelVm<GrokbotUsage>) {
    let (message, button) = frame_text(p);
    w.set_header(header(&p.header));
    w.set_has_usage(p.usage.is_some());
    w.set_message(message);
    w.set_button(button);
    if let Some(u) = &p.usage {
        w.set_pool_title(upper(&u.pool_title));
        w.set_pool_used(text(&u.pool_used_text));
        w.set_tracks(model(u.track.iter().map(track).collect()));
        w.set_breakdown(breakdown(u.breakdown.as_ref()));
        w.set_no_allowance(opt_tr(u.no_allowance_text));
        w.set_daily(daily(u.daily.as_ref()));
        w.set_footer(footer(&u.footer, None));
    }
}

/// Fills a [`ui::CursorVm`].
pub fn apply_cursor(w: &ui::CursorVm<'_>, p: &PanelVm<CursorUsage>) {
    let (message, button) = frame_text(p);
    w.set_header(header(&p.header));
    w.set_has_usage(p.usage.is_some());
    w.set_message(message);
    w.set_button(button);
    if let Some(u) = &p.usage {
        w.set_pool_title(upper(&u.pool_title));
        w.set_tracks(tracks(&u.tracks));
        w.set_daily(daily(u.daily.as_ref()));
        w.set_has_metrics(u.metrics.is_some());
        w.set_metrics(metrics(u.metrics.as_ref().unwrap_or(&no_metrics())));
        w.set_footer(footer(&u.footer, None));
    }
}

/// Fills a [`ui::ClaudeVm`].
pub fn apply_claude(w: &ui::ClaudeVm<'_>, v: &ClaudePanelVm) {
    let p: &PanelVm<ClaudeUsage> = &v.panel;
    let (message, button) = frame_text(p);
    w.set_header(header(&p.header));
    w.set_has_usage(p.usage.is_some());
    w.set_message(message);
    w.set_button(button);
    if let Some(u) = &p.usage {
        w.set_pool_title(upper(&u.pool_title));
        w.set_tracks(tracks(&u.tracks));
        w.set_daily(daily(u.daily.as_ref()));
        w.set_footer(footer(&u.footer, None));
    }
    w.set_has_code(v.code.is_some());
    if let Some(c) = &v.code {
        w.set_code_metrics(metrics(&c.metrics));
        w.set_code_metrics_tag(metrics_tag(Some(&c.metrics)));
        w.set_code_models(models(c.models.as_ref()));
    }
}

/// Fills a [`ui::ChatGptVm`].
pub fn apply_chatgpt(w: &ui::ChatGptVm<'_>, p: &PanelVm<ChatGptUsage>) {
    let (message, button) = frame_text(p);
    w.set_header(header(&p.header));
    w.set_has_usage(p.usage.is_some());
    w.set_message(message);
    w.set_button(button);
    if let Some(u) = &p.usage {
        w.set_pool_title(upper(&u.pool_title));
        w.set_tracks(tracks(&u.tracks));
        w.set_blocked(opt_tr(u.blocked_text));
        w.set_unattributed_limit(opt_tr(u.unattributed_limit));
        w.set_daily(daily(u.daily.as_ref()));
        w.set_footer(footer(&u.footer, None));
    }
}

/// Fills a [`ui::GeminiVm`].
pub fn apply_gemini(w: &ui::GeminiVm<'_>, p: &PanelVm<GeminiUsage>) {
    let (message, button) = frame_text(p);
    w.set_header(header(&p.header));
    w.set_has_usage(p.usage.is_some());
    w.set_message(message);
    w.set_button(button);
    if let Some(u) = &p.usage {
        w.set_groups(model(
            u.groups
                .iter()
                .map(|g| ui::PoolGroupData {
                    title: upper(&g.title),
                    description: opt(g.description.as_deref()),
                    tracks: tracks(&g.tracks),
                    daily: daily(g.daily.as_ref()),
                })
                .collect(),
        ));
        w.set_footer(footer(&u.footer, None));
    }
}

/// Fills a [`ui::OpenCodeVm`].
pub fn apply_opencode(w: &ui::OpenCodeVm<'_>, p: &PanelVm<OpenCodeUsage>) {
    let (message, button) = frame_text(p);
    w.set_header(header(&p.header));
    w.set_has_usage(p.usage.is_some());
    w.set_message(message);
    w.set_button(button);
    if let Some(u) = &p.usage {
        w.set_pool_title(upper(&u.pool_title));
        w.set_tracks(tracks(&u.tracks));
        w.set_estimate_note(opt_tr(u.estimate_note));
        w.set_daily(daily(u.daily.as_ref()));
        w.set_models(models(u.models.as_ref()));
        w.set_has_metrics(u.metrics.is_some());
        w.set_metrics(metrics(u.metrics.as_ref().unwrap_or(&no_metrics())));
        w.set_metrics_tag(metrics_tag(u.metrics.as_ref()));
        w.set_sign_in_label(opt(u.sign_in.as_ref().map(|a| a.label.as_str())));
        w.set_footer(footer(&u.footer, u.error_text.as_deref()));
    }
}

/// Fills a [`ui::OpenRouterVm`].
pub fn apply_openrouter(w: &ui::OpenRouterVm<'_>, v: &OpenRouterPanelVm) {
    let p = &v.panel;
    w.set_header(header(&p.header));
    w.set_has_usage(p.usage.is_some());
    w.set_message(opt(p.message.as_deref()));
    w.set_has_key_entry(v.key_entry.is_some());
    w.set_key_draft(text(&v.key_draft));
    if let Some(e) = &v.key_entry {
        w.set_key_placeholder(text(e.placeholder));
        w.set_key_button(text(&tokenmon_core::i18n::tr(e.button_label)));
        w.set_key_button_enabled(e.button_enabled);
        w.set_key_error(opt(e.error.as_deref()));
    }
    if let Some(u) = &p.usage {
        w.set_budget_title(upper(&tokenmon_core::i18n::tr(u.budget_title)));
        w.set_used_text(opt(u.used_text.as_deref()));
        w.set_tracks(model(u.track.iter().map(track).collect()));
        w.set_no_limit(opt_tr(u.no_limit_text));
        w.set_daily(daily(u.daily.as_ref()));
        w.set_stats(metrics(&u.stats));
        w.set_models(models(u.models.as_ref()));
        w.set_replace_link(if u.replace_link {
            SharedString::from(tokenmon_core::tr!("Replace API Key…"))
        } else {
            SharedString::new()
        });
        let f = FooterVm {
            stale: u.stale.clone(),
            sign_in_again: None,
            sign_out: v.sign_out.clone(),
            saved_resets: None,
        };
        w.set_footer(footer(&f, None));
    }
}

/// Fills a [`ui::OverviewVm`].
pub fn apply_overview(w: &ui::OverviewVm<'_>, v: &OverviewPanelVm) {
    w.set_version(text(&v.version_text));
    w.set_cards(model(
        v.cards
            .iter()
            .map(|c| ui::OverviewCardData {
                logo_key: opt(c.provider.logo_asset_key()),
                title: text(&c.title),
                meta: text(&tokenmon_core::i18n::tr(c.meta).to_uppercase()),
                used_text: text(&c.used_text),
                percent: (c.fraction * 100.0) as f32,
                color: color(c.color),
                caption: opt(c.caption.as_deref()),
                sign_in: opt(c.sign_in.as_ref().map(|s| s.0.as_str())),
                has_sign_out: c.sign_out.is_some(),
                split: breakdown(c.split.as_ref()),
                groups: model(c.groups.iter().map(track).collect()),
            })
            .collect(),
    ));
    w.set_top_providers(model(
        v.top_providers
            .iter()
            .map(|r| ui::SpendRowData {
                logo_key: opt(r.provider.logo_asset_key()),
                title: text(&r.title),
                value: text(&r.value_text),
                percent: (r.fraction * 100.0) as f32,
                color: color(r.color),
            })
            .collect(),
    ));
    w.set_next_resets(model(
        v.next_resets
            .iter()
            .map(|r| ui::ResetRowData {
                logo_key: opt(r.provider.logo_asset_key()),
                title: text(&r.title),
                window: text(&r.window),
                in_text: text(&r.in_text),
            })
            .collect(),
    ));
    w.set_daily_title(upper(&v.daily.title));
    w.set_has_nav(v.daily.has_navigation);
    w.set_can_back(v.daily.can_go_back);
    w.set_can_forward(v.daily.can_go_forward);
    w.set_empty_message(opt_tr(v.daily.chart.empty_message));
    w.set_hours(model(
        v.daily
            .chart
            .columns
            .iter()
            .map(|c| ui::HourBarData {
                bar_height: c.bar_height as f32,
                segments: model(
                    c.segments
                        .iter()
                        .map(|s| ui::HourSegData {
                            height: s.height as f32,
                            color: color(s.color),
                        })
                        .collect(),
                ),
                axis_label: opt(c.axis_label.as_deref()),
                tooltip: text(&c.tooltip),
            })
            .collect(),
    ));
    w.set_legend(model(
        v.daily
            .chart
            .legend
            .iter()
            .map(|l| ui::LegendData {
                title: text(l.title),
                color: color(l.color),
            })
            .collect(),
    ));
}
