//! The Settings window's callbacks reach the view model and the window is
//! refreshed from the backend's persisted truth afterwards.
#![allow(missing_docs, clippy::unwrap_used)]

mod common;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use tokenmon_core::ProviderId;
use tokenmon_ui::settings::bind::create_settings_window;
use tokenmon_ui::settings::fake::{FixedSaveDialog, HostCall, InMemorySettings, RecordingHost};
use tokenmon_ui::settings::{ExportFormat, SettingsBackend, SettingsSnapshot, SettingsViewModel};

struct TestPlatform;
thread_local! {
    static ELAPSED: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
}

impl Platform for TestPlatform {
    fn duration_since_start(&self) -> std::time::Duration {
        ELAPSED.get()
    }

    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

/// Drives every callback of the settings window (one test: Slint platform
/// state is per process) and checks the host calls and persisted settings.
#[test]
fn test_settings_callbacks_route_to_view_model() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let settings = Arc::new(InMemorySettings::new(SettingsSnapshot::default()));
    let host = Arc::new(RecordingHost::default());
    let dialog = Arc::new(FixedSaveDialog {
        answer: Some(PathBuf::from("out.csv")),
        ..FixedSaveDialog::default()
    });
    let vm = Arc::new(SettingsViewModel::new(
        settings.clone(),
        host.clone(),
        dialog.clone(),
    ));
    let w = create_settings_window(vm).unwrap();

    w.invoke_launch_at_login_changed(true);
    w.invoke_desktop_menu_changed(true);
    w.invoke_update_action();
    w.invoke_donate();
    w.invoke_sign_in("grok".into());
    w.invoke_sign_in("not-a-provider".into());
    w.invoke_sign_out("cursor".into());
    w.invoke_openrouter_sign_out();
    w.invoke_clear_history();
    w.invoke_export_history("csv".into());
    // An unknown export format never opens the dialog or calls the host.
    w.invoke_export_history("xml".into());
    w.invoke_quit();
    assert_eq!(
        host.calls(),
        vec![
            HostCall::LaunchAtLogin(true),
            HostCall::DesktopMenu(true),
            HostCall::UpdateAction,
            HostCall::Donate,
            HostCall::SignIn(ProviderId::Grok),
            HostCall::SignOut(ProviderId::Cursor),
            HostCall::SignOutOpenRouter,
            HostCall::ClearHistory,
            HostCall::Export(ExportFormat::Csv, PathBuf::from("out.csv")),
            HostCall::Quit,
        ]
    );
    assert_eq!(dialog.requested.lock().unwrap().len(), 1);

    // Settings-backed callbacks persist and the stepper direction is honoured.
    w.invoke_checks_for_updates_changed(false);
    w.invoke_forecast_checks_changed(true);
    w.invoke_threshold_enabled_changed(true);
    w.invoke_threshold_changed(90.0);
    w.invoke_active_step(-1);
    w.invoke_idle_step(1);
    w.invoke_show_selected_only_changed(true);
    let snap = settings.snapshot();
    assert!(!snap.checks_for_updates);
    assert!(snap.forecast_checks);
    assert!(w.get_forecast_checks());
    assert!(snap.threshold_enabled);
    assert_eq!(snap.threshold_percent, 90.0);
    assert_eq!(snap.active_poll_seconds, 45);
    assert_eq!(snap.idle_poll_seconds, 360);
    assert!(snap.show_selected_provider_only);

    // The window re-reads the clamped value after a change.
    w.invoke_threshold_changed(10.0);
    assert_eq!(settings.snapshot().threshold_percent, 50.0);

    check_openrouter_save_clears_draft_only_when_accepted();
    data_controls();
    language_and_theme();
}

/// A saved OpenRouter key clears the draft; a rejected one keeps it.
fn check_openrouter_save_clears_draft_only_when_accepted() {
    let f = common::fixture(None);
    let vm = Arc::new(SettingsViewModel::new(
        f.settings.clone(),
        f.host.clone(),
        f.dialog.clone(),
    ));
    let w = create_settings_window(vm).unwrap();
    w.set_openrouter_draft("sk-or-v1-abc".into());
    w.invoke_openrouter_save("sk-or-v1-abc".into());
    assert_eq!(w.get_openrouter_draft().as_str(), "");
    assert_eq!(
        f.host.calls(),
        vec![HostCall::SaveOpenRouterKey("sk-or-v1-abc".into())]
    );

    *f.host.fail_with.lock().unwrap() = Some("bad key".into());
    w.set_openrouter_draft("sk-or-v1-bad".into());
    w.invoke_openrouter_save("sk-or-v1-bad".into());
    assert_eq!(w.get_openrouter_draft().as_str(), "sk-or-v1-bad");
}

/// Open Data, page and filter reports, and exercise MCP changes without binding a port.
fn data_controls() {
    use slint::Model;
    use std::sync::atomic::Ordering;
    use tokenmon_core::storage::tokens::TokenRow;
    use tokenmon_ui::settings::bind::{refresh, select_opening_tab};
    let f = common::fixture(None);
    let vm = Arc::new(SettingsViewModel::new(
        f.settings.clone(),
        f.host.clone(),
        f.dialog.clone(),
    ));
    let w = create_settings_window(vm.clone()).unwrap();
    select_opening_tab(&w, &vm);
    w.set_current_tab(0);
    refresh(&w, &vm);
    let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    *f.host.tokens.lock().unwrap() = (0..10)
        .map(|i| TokenRow {
            day: date + chrono::Days::new(i),
            provider: ProviderId::Claude,
            model: "test".to_owned(),
            tokens: 42,
        })
        .collect();
    w.set_current_tab(3);
    refresh(&w, &vm);
    assert_eq!(w.get_trend().row_count(), 7);
    w.invoke_board_send();
    assert!(!w.get_sending());
    w.invoke_board_refresh();
    assert!(!w.get_board_busy());
    w.invoke_board_profile("fox".into());
    assert!(w.get_board_error());
    assert!(w.get_has_older());
    w.set_report_page(1);
    w.invoke_update_report();
    assert_eq!(w.get_trend().row_count(), 3);
    assert!(!w.get_has_older());
    w.set_report_page(0);
    for period in 0..=2 {
        w.set_report_period(period);
        for provider in 0..=4 {
            w.set_report_provider(provider);
            w.invoke_update_report();
            assert_eq!(
                w.get_token_total().as_str(),
                if provider <= 1 { "420" } else { "0" }
            );
        }
    }
    w.set_report_provider(0);
    w.set_report_period(0);
    let mut tokens = f.host.tokens.lock().unwrap();
    tokens.truncate(1);
    drop(tokens);
    for (lang, count, label, exact) in [
        ("en", 33_671_870_300, "33.67B", "33,671,870,300"),
        ("en", 14_932_044, "14.93M", "14,932,044"),
        ("en", 1_000_000, "1M", "1,000,000"),
        ("en", 999_995_000, "1B", "999,995,000"),
        ("de", 1_234_567_890, "1,23\u{a0}Mrd.", "1.234.567.890"),
        ("es", 685_350, "685.350", "685.350"),
        ("hi", 685_350, "6,85,350", "6,85,350"),
    ] {
        f.host.tokens.lock().unwrap()[0].tokens = count;
        tokenmon_core::i18n::with_language(lang, || w.invoke_update_report());
        assert_eq!(w.get_token_total().as_str(), label);
        assert_eq!(w.get_exact_total().as_str(), exact);
        for rows in [w.get_trend(), w.get_top_models()] {
            let row = rows.row_data(0).unwrap();
            assert_eq!(row.count.as_str(), label);
            assert_eq!(row.exact.as_str(), exact);
        }
    }
    w.invoke_export_tokens("unknown".into());
    w.invoke_export_tokens("csv".into());
    assert_eq!(f.dialog.requested.lock().unwrap().len(), 1);
    assert_eq!(w.get_token_error().as_str(), "");
    w.set_board_confirm("rotate".into());
    w.invoke_board_action("on".into());
    assert!(w.get_board_error());
    assert_eq!(w.get_board_confirm().as_str(), "");
    assert!(!w.get_board_enabled());
    w.invoke_reveal_mcp();
    assert_eq!(w.get_mcp_secret().as_str(), "");
    for raw in ["bad", "0", "65536"] {
        w.invoke_configure_mcp(true, raw.into(), false);
        assert!(w.get_mcp_error());
        assert!(!w.get_mcp_enabled());
    }
    w.invoke_configure_mcp(true, "48888".into(), false);
    assert!(w.get_mcp_enabled());
    assert!(!w.get_mcp_ready());
    assert!(!w.get_mcp_error());
    *f.host.listener.lock().unwrap() = Some((true, 48888, 48888));
    w.invoke_check_mcp();
    assert!(w.get_mcp_ready());
    w.set_mcp_secret("stale".into());
    f.host.refuse.store(true, Ordering::SeqCst);
    w.invoke_configure_mcp(true, "1".into(), true);
    assert_eq!(w.get_mcp_secret().as_str(), "");
    assert!(w.get_mcp_ready());
    f.host.refuse.store(false, Ordering::SeqCst);
    w.invoke_configure_mcp(true, "1".into(), true);
    assert!(!w.get_mcp_ready());
    assert_eq!(w.get_mcp_port().as_str(), "48888");
    assert_eq!(f.host.questions.lock().unwrap().len(), 2);
    w.invoke_configure_mcp(false, "".into(), false);
    assert!(!w.get_mcp_enabled());
    *f.host.listener.lock().unwrap() = Some((true, 48888, 48888));
    ELAPSED.set(std::time::Duration::from_millis(380));
    slint::platform::update_timers_and_animations();
    assert!(w.get_mcp_ready());
}

/// Invalid dropdown indices must preserve the last valid selection.
fn language_and_theme() {
    use tokenmon_ui::settings::{ProductCategory, SettingsChange};
    let f = common::fixture(None);
    let vm = Arc::new(SettingsViewModel::new(
        f.settings.clone(),
        f.host.clone(),
        f.dialog.clone(),
    ));
    let w = create_settings_window(vm.clone()).unwrap();
    w.invoke_theme_changed(2);
    w.invoke_language_changed(1);
    for i in [-1, 9999] {
        w.invoke_theme_changed(i);
        w.invoke_language_changed(i);
    }
    let snap = f.settings.snapshot();
    assert_eq!(snap.language, tokenmon_core::i18n::LOCALES[0].code);
    assert_eq!(
        snap.theme_preference,
        tokenmon_core::settings::ThemePreference::ALL[2]
    );
    w.invoke_language_changed(0);
    assert_eq!(f.settings.snapshot().language, "");
    f.settings
        .apply(SettingsChange::ProductVisible(ProductCategory::Voice, true));
    assert!(
        f.settings
            .snapshot()
            .visible_products
            .contains(&ProductCategory::Voice)
    );
    let order = f.settings.snapshot().provider_order;
    f.settings.apply(SettingsChange::MoveProvider {
        moving: ProviderId::Overview,
        target: ProviderId::Grok,
    });
    assert_eq!(f.settings.snapshot().provider_order, order);
    let single = Arc::new(InMemorySettings::new(SettingsSnapshot {
        enabled_providers: [ProviderId::Grok].into_iter().collect(),
        selected_provider: ProviderId::Grok,
        ..Default::default()
    }));
    let model = SettingsViewModel::new(single.clone(), f.host.clone(), f.dialog.clone());
    model.set_provider_enabled("claude", false);
    model.set_provider_enabled("claude", true);
    model.set_provider_enabled("grok", false);
    assert_eq!(single.snapshot().selected_provider, ProviderId::Overview);
}
