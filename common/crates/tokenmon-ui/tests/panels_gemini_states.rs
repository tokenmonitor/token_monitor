//! Gemini panel wording for a missing Antigravity CLI versus a signed-out one.

use tokenmon_core::ProviderId;
use tokenmon_ui::panels::common::{PanelContext, PanelKind, ProviderStatus};
use tokenmon_ui::panels::gemini::{GeminiInput, SETUP_TEXT, SIGNED_OUT_TEXT, build_gemini};

fn ctx() -> PanelContext<'static> {
    PanelContext {
        now: chrono::DateTime::from_timestamp(1_783_900_800, 0).expect("a valid instant"),
        calendar: tokenmon_core::usage::Calendar::utc(),
    }
}

fn panel(
    has_auth_error: bool,
) -> tokenmon_ui::panels::common::PanelVm<tokenmon_ui::panels::gemini::GeminiUsage> {
    let input = GeminiInput {
        status: ProviderStatus {
            needs_sign_in: true,
            has_auth_error,
            ..ProviderStatus::default()
        },
        snapshot: None,
    };
    build_gemini(&input, &ctx())
}

/// Without `agy` (no auth error) the panel asks to install the CLI, and its
/// button opens the Antigravity CLI page.
#[test]
fn test_missing_agy_asks_to_install_it() {
    let vm = panel(false);
    assert_eq!(vm.kind, PanelKind::SignedOut);
    assert_eq!(vm.message.as_deref(), Some(SETUP_TEXT));
    assert_eq!(vm.sign_in.expect("a setup button").provider, ProviderId::Gemini);
}

/// Regression: a signed-out `agy` (the session carries agy's auth error) used
/// to show the same install text; it now says the CLI is signed out.
#[test]
fn test_signed_out_agy_asks_to_sign_in_not_to_install() {
    let vm = panel(true);
    assert_eq!(vm.kind, PanelKind::SignedOut);
    assert_eq!(vm.message.as_deref(), Some(SIGNED_OUT_TEXT));
    assert_ne!(SIGNED_OUT_TEXT, SETUP_TEXT);
}
