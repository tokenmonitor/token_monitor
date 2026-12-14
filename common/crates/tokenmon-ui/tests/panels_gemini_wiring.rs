//! Gemini reaches the panel: `connect_all` wires its button, and an `agy`
//! snapshot converts into the panel's input.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::rc::Rc;

use slint::ComponentHandle;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use tokenmon_core::ProviderId;
use tokenmon_provider_gemini::parse_usage;
use tokenmon_ui::panels::events::{PanelEvent, PanelHandler, connect_all};
use tokenmon_ui::panels::gemini::GeminiSnapshotInput;
use tokenmon_ui::panels::ui;

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

/// `connect_all` wires every panel, Gemini included: its button asks to open
/// the Antigravity CLI page (`SignIn(Gemini)`), and the shared callbacks work.
#[test]
fn test_connect_all_wires_the_gemini_panel() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let log: Rc<RefCell<Vec<PanelEvent>>> = Rc::default();
    let sink = log.clone();
    let handler: PanelHandler = Rc::new(move |e| sink.borrow_mut().push(e));
    let w = ui::PanelWindow::new().unwrap();
    connect_all(&w, &handler);

    let gemini = w.global::<ui::GeminiVm>();
    gemini.invoke_sign_in();
    gemini.invoke_open_settings();
    w.global::<ui::ClaudeVm>().invoke_sign_in();
    w.global::<ui::PanelChrome>().invoke_quit();

    assert_eq!(
        *log.borrow(),
        vec![
            PanelEvent::SignIn(ProviderId::Gemini),
            PanelEvent::OpenSettings,
            PanelEvent::SignIn(ProviderId::Claude),
            PanelEvent::Quit,
        ]
    );
}

/// The recorded `agy usage --json` output becomes one group per pool, with the
/// 5-hour and weekly windows as used percents and the unused group flagged.
#[test]
fn test_agy_snapshot_converts_to_panel_input() {
    let text = include_str!("../../tokenmon-provider-gemini/tests/fixtures/usage.json");
    let now = chrono::DateTime::parse_from_rfc3339("2026-12-08T14:00:00Z")
        .unwrap()
        .to_utc();
    let snap = parse_usage(text, now).unwrap();
    let input = GeminiSnapshotInput::from(&snap);

    assert_eq!(input.groups.len(), 2);
    let gemini = &input.groups[0];
    assert_eq!(gemini.name, "Gemini Models");
    assert!(
        gemini
            .description
            .as_deref()
            .unwrap()
            .contains("Gemini 4 Neon")
    );
    assert!(!gemini.untouched);
    let five = gemini.five_hour.as_ref().unwrap();
    let weekly = gemini.weekly.as_ref().unwrap();
    assert!(
        (five.used_percent - 26.17).abs() < 0.01,
        "{}",
        five.used_percent
    );
    assert!(
        (weekly.used_percent - 8.25).abs() < 0.01,
        "{}",
        weekly.used_percent
    );
    assert_eq!(
        weekly.resets_at.map(|t| t.to_rfc3339()),
        Some("2026-12-15T03:37:35+00:00".to_owned())
    );

    let third_party = &input.groups[1];
    assert!(third_party.untouched);
    assert_eq!(third_party.weekly.as_ref().unwrap().used_percent, 0.0);
}
