//! The Claude panel lists this month's Claude Code models only when there are
//! some.
#![allow(missing_docs, clippy::unwrap_used)]

mod panels_common;

use std::rc::Rc;

use panels_common::{ctx, status};
use slint::ComponentHandle;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use tokenmon_ui::panels::bridge::apply_claude;
use tokenmon_ui::panels::claude_chatgpt::{
    ClaudeCodeInput, ClaudeInput, CodeModelInput, CodeTotalsInput, build_claude,
};
use tokenmon_ui::panels::ui;

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}

fn input(month_models: Vec<CodeModelInput>) -> ClaudeInput {
    let totals = || CodeTotalsInput {
        tokens: 1_500_000,
        cost_usd: 12.5,
        has_unpriced: false,
    };
    ClaudeInput {
        status: status(),
        snapshot: None,
        code: Some(ClaudeCodeInput {
            month: totals(),
            all_time: totals(),
            month_models,
            models_expanded: true,
        }),
    }
}

/// A month without models takes the models card off the panel again.
/// One test: Slint platform state is per process.
#[test]
fn test_models_card_shows_only_with_models() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let window = ui::PanelWindow::new().unwrap();
    let panel = window.global::<ui::ClaudeVm>();
    let model = CodeModelInput {
        name: "Opus".into(),
        is_unpriced: false,
        cost_usd: 10.0,
        share_percent: 100.0,
        hover: None,
    };
    apply_claude(&panel, &build_claude(&input(vec![model]), &ctx()));
    assert!(panel.get_has_code() && panel.get_code_models().present);
    apply_claude(&panel, &build_claude(&input(Vec::new()), &ctx()));
    assert!(panel.get_has_code() && !panel.get_code_models().present);
}
