//! Glue between the generated Slint `SettingsWindow` and the
//! [`SettingsViewModel`]: pushes a [`SettingsScreen`] into properties and routes
//! callbacks back into view-model intents.

use std::rc::Rc;
use std::sync::Arc;

use icu_decimal::{DecimalFormatter, input::Decimal, options::DecimalFormatterOptions};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::model::ExportFormat;
use super::screen::{
    ACCOUNTS_FOOTER, ALERTS_FOOTER, AccountRow, CATEGORIES_FOOTER, HISTORY_FOOTER,
    PROVIDERS_FOOTER, ProviderRow, SettingsScreen, SettingsTab, ToggleRow, UPDATES_FOOTER,
};
use super::view_model::{SettingsViewModel, Step};

mod generated {
    #![allow(
        missing_docs,
        clippy::all,
        clippy::pedantic,
        clippy::unwrap_used,
        clippy::todo,
        unused
    )]
    include!(concat!(env!("OUT_DIR"), "/settings.rs"));
}
pub use generated::{AccountRowData, ProviderRowData, SettingsWindow, ToggleRowData};

fn toggle_rows(rows: &[ToggleRow]) -> ModelRc<ToggleRowData> {
    let v: Vec<_> = rows
        .iter()
        .map(|r| ToggleRowData {
            id: r.id.as_str().into(),
            label: r.label.as_str().into(),
            on: r.on,
            enabled: r.enabled,
            logo: r.logo.as_str().into(),
        })
        .collect();
    ModelRc::new(VecModel::from(v))
}

fn provider_rows(rows: &[ProviderRow]) -> ModelRc<ProviderRowData> {
    let v: Vec<_> = rows
        .iter()
        .map(|r| ProviderRowData {
            id: r.id.as_str().into(),
            name: r.name.as_str().into(),
            logo: r.logo.as_str().into(),
            enabled: r.enabled,
            toggle_enabled: r.toggle_enabled,
            position: r.position,
        })
        .collect();
    ModelRc::new(VecModel::from(v))
}

fn account_rows(rows: &[AccountRow]) -> ModelRc<AccountRowData> {
    let v: Vec<_> = rows
        .iter()
        .map(|r| AccountRowData {
            id: r.id.as_str().into(),
            name: r.name.as_str().into(),
            logo: r.logo.as_str().into(),
            subtitle: r.subtitle.as_str().into(),
            signed_in: r.signed_in,
            error: r.error.as_str().into(),
        })
        .collect();
    ModelRc::new(VecModel::from(v))
}

/// Pushes every display value into the window's properties.
#[allow(clippy::many_single_char_names)]
pub fn apply_screen(w: &SettingsWindow, s: &SettingsScreen) {
    let g = &s.general;
    w.set_launch_at_login(g.launch_at_login);
    w.set_desktop_menu(g.desktop_menu);
    w.set_checks_for_updates(g.checks_for_updates);
    w.set_forecast_checks(g.forecast_checks);
    w.set_theme_index(g.theme_index);
    w.set_language_index(g.language_index);
    w.set_language_names(slint::ModelRc::new(slint::VecModel::from(
        g.language_names
            .iter()
            .map(|n| slint::SharedString::from(n.as_str()))
            .collect::<Vec<_>>(),
    )));
    w.set_language_flags(slint::ModelRc::new(slint::VecModel::from(
        g.language_flags
            .iter()
            .map(|n| slint::SharedString::from(n.as_str()))
            .collect::<Vec<_>>(),
    )));
    w.set_version_text(g.version_text.as_str().into());
    w.set_update_action_title(g.update_action_title.as_str().into());
    w.set_update_can_act(g.update_can_act);
    w.set_update_status_message(g.update_status_message.as_str().into());
    w.set_active_text(g.active_text.as_str().into());
    w.set_active_can_decrement(g.active_can_decrement);
    w.set_active_can_increment(g.active_can_increment);
    w.set_idle_text(g.idle_text.as_str().into());
    w.set_idle_can_decrement(g.idle_can_decrement);
    w.set_idle_can_increment(g.idle_can_increment);
    let lines: Vec<SharedString> = g.refresh_lines.iter().map(|l| l.as_str().into()).collect();
    w.set_refresh_lines(ModelRc::new(VecModel::from(lines)));
    w.set_refresh_error(g.refresh_error.as_str().into());
    w.set_threshold_enabled(g.threshold_enabled);
    w.set_threshold_text(g.threshold_text.as_str().into());
    w.set_threshold_percent(g.threshold_percent as f32);
    w.set_alert_rows(toggle_rows(&g.alert_rows));
    w.set_updates_footer(tokenmon_core::i18n::tr(UPDATES_FOOTER).as_ref().into());
    w.set_alerts_footer(tokenmon_core::i18n::tr(ALERTS_FOOTER).as_ref().into());

    let p = &s.providers;
    w.set_provider_rows(provider_rows(&p.rows));
    w.set_providers_footer(tokenmon_core::i18n::tr(PROVIDERS_FOOTER).as_ref().into());
    w.set_show_selected_only(p.show_selected_only);
    w.set_graph_rows(toggle_rows(&p.graph_rows));
    w.set_menu_bar_footer(p.menu_bar_footer.as_str().into());

    let a = &s.accounts;
    w.set_account_rows(account_rows(&a.rows));
    w.set_accounts_footer(tokenmon_core::i18n::tr(ACCOUNTS_FOOTER).as_ref().into());
    w.set_accounts_privacy_note(a.privacy_note.as_str().into());
    w.set_openrouter_connected(a.openrouter_connected);
    w.set_openrouter_error(a.openrouter_error.as_str().into());

    let d = &s.data;
    w.set_category_rows(toggle_rows(&d.category_rows));
    w.set_categories_footer(tokenmon_core::i18n::tr(CATEGORIES_FOOTER).as_ref().into());
    w.set_history_footer(tokenmon_core::i18n::tr(HISTORY_FOOTER).as_ref().into());
    w.set_export_error(d.export_error.as_str().into());
    w.set_store_failed_text(d.store_failed_text.as_str().into());
}

/// Creates the window, fills it and routes every callback to `vm`.
///
/// Each callback runs the intent and then re-reads the whole screen, so the
/// window always shows the backend's clamped, persisted truth.
#[allow(clippy::needless_pass_by_value)]
pub fn create_settings_window(
    vm: Arc<SettingsViewModel>,
) -> Result<Rc<SettingsWindow>, slint::PlatformError> {
    let w = Rc::new(SettingsWindow::new()?);
    crate::i18n::reapply();
    apply_screen(&w, &vm.screen());
    wire(&w, &vm);
    wire_report(&w, &vm);
    wire_board(&w, &vm);
    wire_mcp(&w, &vm);
    Ok(w)
}

/// Renders Settings (window background and Fluent widgets) with the light or
/// dark palette.
pub fn apply_theme(w: &SettingsWindow, theme: tokenmon_core::AppTheme) {
    w.set_dark(theme.is_dark());
}

/// Re-reads the view model into `w` (call when the window is shown, and after
/// external status changes such as a completed sign-in).
pub fn refresh(w: &SettingsWindow, vm: &SettingsViewModel) {
    apply_screen(w, &vm.screen());
    w.set_board_confirm(SharedString::new());
    update_board(w, vm);
    w.set_mcp_secret(SharedString::new());
    update_mcp(w, vm);
    if w.get_current_tab() == 3 {
        update_report(w, vm);
    }
}

/// Selects the tab Settings opens on (call each time the window is shown, not
/// on every refresh): Accounts on first run, otherwise the tab left open.
pub fn select_opening_tab(w: &SettingsWindow, vm: &SettingsViewModel) {
    let last = SettingsTab::from_index(w.get_current_tab());
    w.set_current_tab(vm.opening_tab(last).index());
}

macro_rules! route {
    ($w:expr, $vm:expr, $setter:ident, |$vmv:ident $(, $arg:ident)*| $body:expr) => {{
        let weak = $w.as_weak();
        let $vmv = Arc::clone($vm);
        $w.$setter(move |$($arg),*| {
            $body;
            if let Some(win) = weak.upgrade() {
                apply_screen(&win, &$vmv.screen());
            }
        });
    }};
}

fn step(d: i32) -> Step {
    if d < 0 { Step::Down } else { Step::Up }
}

fn wire(w: &Rc<SettingsWindow>, vm: &Arc<SettingsViewModel>) {
    route!(w, vm, on_launch_at_login_changed, |vm, v| vm
        .set_launch_at_login(v));
    route!(w, vm, on_desktop_menu_changed, |vm, v| vm
        .set_desktop_menu(v));
    route!(w, vm, on_checks_for_updates_changed, |vm, v| vm
        .set_checks_for_updates(v));
    route!(w, vm, on_forecast_checks_changed, |vm, v| vm
        .set_forecast_checks(v));
    route!(w, vm, on_theme_changed, |vm, i| vm.set_theme_index(i));
    route!(w, vm, on_language_changed, |vm, i| vm.set_language_index(i));
    route!(w, vm, on_donate, |vm| vm.donate());
    route!(w, vm, on_update_action, |vm| vm.update_primary_action());
    route!(w, vm, on_active_step, |vm, d| vm.step_active(step(d)));
    route!(w, vm, on_idle_step, |vm, d| vm.step_idle(step(d)));
    route!(w, vm, on_threshold_enabled_changed, |vm, v| vm
        .set_threshold_enabled(v));
    route!(w, vm, on_threshold_changed, |vm, v| vm
        .set_threshold_percent(f64::from(v)));
    route!(w, vm, on_alert_provider_changed, |vm, id, on| vm
        .set_alert_provider(id.as_str(), on));
    route!(w, vm, on_quit, |vm| vm.quit());
    {
        let vm = vm.clone();
        w.on_confirm(move |question| vm.confirm(question.as_str()));
    }
    route!(w, vm, on_provider_enabled_changed, |vm, id, on| vm
        .set_provider_enabled(id.as_str(), on));
    route!(w, vm, on_move_provider, |vm, id, pos| vm
        .move_provider(id.as_str(), pos));
    route!(w, vm, on_show_selected_only_changed, |vm, v| vm
        .set_show_selected_only(v));
    route!(w, vm, on_graph_changed, |vm, id, on| vm
        .set_menu_bar_graph(id.as_str(), on));
    route!(w, vm, on_sign_in, |vm, id| vm.sign_in(id.as_str()));
    route!(w, vm, on_sign_out, |vm, id| vm.sign_out(id.as_str()));
    route!(w, vm, on_openrouter_sign_out, |vm| vm.sign_out_openrouter());
    route!(w, vm, on_category_changed, |vm, id, on| vm
        .set_product_visible(id.as_str(), on));
    route!(w, vm, on_clear_history, |vm| vm.clear_history());
    route!(w, vm, on_export_history, |vm, f| {
        if let Some(fmt) = ExportFormat::from_extension(f.as_str()) {
            vm.export_history(fmt);
        }
    });
    wire_openrouter_save(w, vm);
}

/// The save callback also clears the draft field when the key was accepted.
fn wire_openrouter_save(w: &Rc<SettingsWindow>, vm: &Arc<SettingsViewModel>) {
    let weak = w.as_weak();
    let vm = Arc::clone(vm);
    w.on_openrouter_save(move |draft| {
        let accepted = vm.save_openrouter_key(draft.as_str());
        if let Some(win) = weak.upgrade() {
            if accepted {
                win.set_openrouter_draft(SharedString::new());
            }
            apply_screen(&win, &vm.screen());
        }
    });
}

fn wire_report(w: &Rc<SettingsWindow>, vm: &Arc<SettingsViewModel>) {
    let weak = w.as_weak();
    let model = Arc::clone(vm);
    w.on_update_report(move || {
        if let Some(win) = weak.upgrade() {
            update_report(&win, &model);
        }
    });
    let weak = w.as_weak();
    let model = Arc::clone(vm);
    w.on_export_tokens(move |extension| {
        if let (Some(win), Some(format)) = (
            weak.upgrade(),
            ExportFormat::from_extension(extension.as_str()),
        ) {
            let error = model.export_tokens(format).err().unwrap_or_default();
            win.set_token_error(error.into());
        }
    });
}

// Format once per report language. Never scale chart weights or exported counts.
struct TokenCounts(Option<DecimalFormatter>);

impl TokenCounts {
    fn current() -> Self {
        let formatter = tokenmon_core::i18n::language()
            .parse::<icu_locale_core::Locale>()
            .ok()
            .and_then(|locale| {
                DecimalFormatter::try_new(locale.into(), DecimalFormatterOptions::default()).ok()
            });
        Self(formatter)
    }

    fn format(&self, count: u64) -> (SharedString, SharedString) {
        let mut value = Decimal::from(count);
        let render = |n: &Decimal| {
            self.0
                .as_ref()
                .map_or_else(|| n.to_string(), |f| f.format_to_string(n))
        };
        let exact = SharedString::from(render(&value));
        if count < 1_000_000 {
            return (exact.clone(), exact);
        }
        // Promote at the rounding boundary so the label never says 1,000M.
        let billions = count >= 999_995_000;
        value.multiply_pow10(if billions { -9 } else { -6 });
        value.round(-2);
        value.trim_end();
        let number = render(&value);
        let short = if billions {
            tokenmon_core::tr!("{}B", number)
        } else {
            tokenmon_core::tr!("{}M", number)
        };
        (short.into(), exact)
    }
}

fn lines(counts: &TokenCounts, items: Vec<(String, u64)>) -> ModelRc<generated::UsageLine> {
    let max = items.iter().map(|(_, n)| *n).max().unwrap_or(1).max(1);
    let rows: Vec<_> = items
        .into_iter()
        .map(|(label, n)| {
            let (count, exact) = counts.format(n);
            generated::UsageLine {
                label: label.replace(char::is_control, " ").into(),
                count,
                exact,
                fraction: n as f32 / max as f32,
            }
        })
        .collect();
    ModelRc::new(VecModel::from(rows))
}

fn update_report(w: &SettingsWindow, vm: &SettingsViewModel) {
    use tokenmon_core::{
        ProviderId,
        storage::tokens::{Period, report},
    };
    const PAGE: usize = 7;
    let provider = match w.get_report_provider() {
        1 => Some(ProviderId::Claude),
        2 => Some(ProviderId::Cursor),
        3 => Some(ProviderId::OpenCode),
        4 => Some(ProviderId::OpenRouter),
        _ => None,
    };
    let period = match w.get_report_period() {
        1 => Period::Week,
        2 => Period::Month,
        _ => Period::Day,
    };
    let (rows, failed) = vm.token_rows();
    let data = report(&rows, provider, period);
    let offset = usize::try_from(w.get_report_page())
        .unwrap_or(0)
        .saturating_mul(PAGE);
    w.set_archive_failed(failed);
    w.set_has_older(data.trend.len() > offset.saturating_add(PAGE));
    let counts = TokenCounts::current();
    let (total, exact) = counts.format(data.total);
    w.set_token_total(total);
    w.set_exact_total(exact);
    w.set_trend(lines(
        &counts,
        data.trend
            .into_iter()
            .rev()
            .skip(offset)
            .take(PAGE)
            .map(|(date, n)| (date.to_string(), n))
            .collect(),
    ));
    w.set_top_models(lines(&counts, data.models.into_iter().take(5).collect()));
}

fn update_board(w: &SettingsWindow, vm: &SettingsViewModel) {
    let (on, id) = vm.host.board_status();
    if w.get_board_id().as_str() != id || w.get_board_enabled() != on {
        w.set_sending(false);
        w.set_send_status(SharedString::new());
        w.set_board_name(SharedString::new());
        w.set_profile_review(false);
        w.set_profile_state(0);
        w.set_board_result(SharedString::new());
        w.set_board_busy(false);
    }
    w.set_board_interval(match vm.host.board_minutes() {
        15 => 2,
        30 => 1,
        _ => 0,
    });
    w.set_board_enabled(on);
    w.set_board_mix(vm.host.board_mix());
    let icon = crate::join::Identicon::of(&id);
    w.set_board_cells(icon.model());
    w.set_board_tint(icon.tint());
    w.set_board_short_id(crate::join::short_id(&id).into());
    w.set_board_id(id.into());
}

fn wire_send(w: &Rc<SettingsWindow>, vm: &Arc<SettingsViewModel>) {
    use super::model::ReportOutcome;
    let weak = w.as_weak();
    let model = vm.clone();
    w.on_board_send(move || {
        let Some(w) = weak.upgrade() else {
            return;
        };
        if !w.get_board_enabled() || w.get_sending() {
            return;
        }
        w.set_sending(true);
        w.set_send_status(SharedString::new());
        let target = w.as_weak();
        let id = w.get_board_id().to_string();
        model.host.board_send(Box::new(move |outcome| {
            let _ = target.upgrade_in_event_loop(move |w| {
                if !w.get_board_enabled() || w.get_board_id().as_str() != id {
                    return;
                }
                w.set_sending(false);
                let message = match outcome {
                    ReportOutcome::Cancelled => return,
                    ReportOutcome::Queued => tokenmon_core::tr!("Report queued").to_string(),
                    ReportOutcome::Empty => tokenmon_core::tr!("No usage data yet.").to_string(),
                    ReportOutcome::Unavailable => {
                        tokenmon_core::tr!("Leaderboard unavailable").to_string()
                    }
                    ReportOutcome::Rejected(status) => {
                        tokenmon_core::tr!("Usage request failed (HTTP {}).", status).to_string()
                    }
                };
                w.set_send_status(message.into());
            });
        }));
    });
}

fn wire_board(w: &Rc<SettingsWindow>, vm: &Arc<SettingsViewModel>) {
    update_board(w, vm);
    wire_send(w, vm);
    let weak = w.as_weak();
    let model = vm.clone();
    w.on_board_profile(move |name| {
        let Some(w) = weak.upgrade() else {
            return;
        };
        if w.get_profile_state() == 1 {
            return;
        }
        w.set_profile_review(false);
        w.set_board_error(false);
        let id = w.get_board_id().to_string();
        let target = w.as_weak();
        w.set_profile_state(1);
        if !model.host.board_profile(
            name.as_str(),
            Box::new(move |queued| {
                let _ = target.upgrade_in_event_loop(move |w| {
                    if w.get_board_id().as_str() == id {
                        w.set_profile_state(if queued { 2 } else { 3 });
                    }
                });
            }),
        ) {
            w.set_profile_state(0);
            w.set_board_error(true);
        }
    });
    let weak = w.as_weak();
    let model = vm.clone();
    w.on_board_set_mix(move |show| {
        let Some(w) = weak.upgrade() else {
            return;
        };
        w.set_board_error(false);
        w.set_board_mix_busy(true);
        let (target, host) = (w.as_weak(), model.clone());
        if !model.host.board_set_mix(
            show,
            Box::new(move |queued| {
                let _ = target.upgrade_in_event_loop(move |w| {
                    w.set_board_mix_busy(false);
                    // The switch shows what the service accepted.
                    w.set_board_mix(!show);
                    w.set_board_mix(host.host.board_mix());
                    w.set_profile_state(if queued { 0 } else { 3 });
                });
            }),
        ) {
            w.set_board_mix_busy(false);
            w.set_board_mix(!show);
            w.set_board_mix(model.host.board_mix());
            w.set_board_error(true);
        }
    });
    let weak = w.as_weak();
    let model = vm.clone();
    w.on_board_refresh(move || {
        let Some(w) = weak.upgrade() else {
            return;
        };
        if w.get_board_busy() || !w.get_board_enabled() {
            return;
        }
        let id = w.get_board_id().to_string();
        w.set_board_busy(true);
        let target = w.as_weak();
        model.host.board_refresh(Box::new(move |result| {
            let _ = target.upgrade_in_event_loop(move |w| {
                if w.get_board_enabled() && w.get_board_id().as_str() == id {
                    w.set_board_busy(false);
                    w.set_board_result(
                        result
                            .unwrap_or_else(|| {
                                tokenmon_core::tr!("Leaderboard unavailable").to_string()
                            })
                            .into(),
                    );
                }
            });
        }));
    });
    let weak = w.as_weak();
    let model = vm.clone();
    w.on_board_action(move |action| {
        let Some(w) = weak.upgrade() else {
            return;
        };
        w.set_board_confirm(SharedString::new());
        w.set_board_error(false);
        let path = match action.as_str() {
            "export" => rfd::FileDialog::new()
                .set_file_name("TokenMon-private.key")
                .save_file(),
            "import" => rfd::FileDialog::new().pick_file(),
            _ => None,
        };
        if matches!(action.as_str(), "export" | "import") && path.is_none() {
            return;
        }
        let ok = model.host.board_action(action.as_str(), path.as_deref());
        update_board(&w, &model);
        w.set_board_error(!ok);
    });
}

fn update_mcp(w: &SettingsWindow, vm: &SettingsViewModel) {
    let (enabled, port, bound) = vm.host.mcp_status();
    w.set_mcp_enabled(enabled);
    w.set_mcp_port(port.to_string().into());
    w.set_mcp_ready(enabled && bound == port);
}

fn wire_mcp(w: &Rc<SettingsWindow>, vm: &Arc<SettingsViewModel>) {
    update_mcp(w, vm);
    let weak = w.as_weak();
    let model = vm.clone();
    w.on_check_mcp(move || {
        if let Some(w) = weak.upgrade() {
            update_mcp(&w, &model);
        }
    });
    let weak = w.as_weak();
    let model = vm.clone();
    w.on_reveal_mcp(move || {
        if let Some(w) = weak.upgrade() {
            w.set_mcp_secret(model.host.mcp_token().unwrap_or_default().into());
        }
    });
    let weak = w.as_weak();
    let model = vm.clone();
    w.on_configure_mcp(move |enable, raw, rotate| {
        let Some(w) = weak.upgrade() else {
            return;
        };
        w.set_mcp_secret(SharedString::new());
        if rotate && !model.confirm(&tokenmon_core::tr!("Replace API Key…")) {
            return;
        }
        let port = if enable && !rotate {
            raw.parse::<u16>().ok()
        } else {
            Some(model.host.mcp_status().1)
        };
        let ok = port.is_some_and(|p| p != 0 && model.host.configure_mcp(enable, p, rotate));
        w.set_mcp_error(!ok);
        update_mcp(&w, &model);
        let weak = w.as_weak();
        let model = model.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(350), move || {
            if let Some(w) = weak.upgrade() {
                update_mcp(&w, &model);
            }
        });
    });
}
