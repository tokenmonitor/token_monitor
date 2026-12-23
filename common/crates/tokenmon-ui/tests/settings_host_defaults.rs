//! A host that provides only the required methods gets safe defaults: the
//! leaderboard and local-server controls stay off and report nothing.
#![allow(missing_docs)]

use std::path::Path;
use std::sync::{Arc, Mutex};

use tokenmon_core::ProviderId;
use tokenmon_ui::settings::model::ReportOutcome;
use tokenmon_ui::settings::{ExportFormat, HostStatus, SettingsHost};

struct Minimal;

impl SettingsHost for Minimal {
    fn status(&self) -> HostStatus {
        HostStatus::default()
    }
    fn set_launch_at_login(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn set_desktop_menu(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
    fn update_primary_action(&self) {}
    fn donate(&self) {}
    fn quit(&self) {}
    fn confirm(&self, _: &str) -> bool {
        false
    }
    fn sign_in(&self, _: ProviderId) {}
    fn sign_out(&self, _: ProviderId) {}
    fn save_openrouter_key(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn sign_out_openrouter(&self) {}
    fn export_history(&self, _: ExportFormat, _: &Path) -> Result<(), String> {
        Ok(())
    }
    fn clear_history(&self) {}
}

#[test]
fn test_default_host_leaves_the_leaderboard_and_mcp_off() {
    let host = Minimal;
    let sent = Arc::new(Mutex::new(None));
    let slot = sent.clone();
    host.board_send(Box::new(move |outcome| {
        *slot.lock().expect("slot") = Some(outcome);
    }));
    assert_eq!(
        *sent.lock().expect("slot"),
        Some(ReportOutcome::Unavailable)
    );
    assert_eq!(host.board_minutes(), 60);
    assert_eq!(host.board_status(), (false, String::new()));
    assert!(!host.board_profile("fox", Box::new(|_| panic!("never queued"))));
    let refreshed = Arc::new(Mutex::new(Some(String::from("stale"))));
    let slot = refreshed.clone();
    host.board_refresh(Box::new(move |text| *slot.lock().expect("slot") = text));
    assert_eq!(*refreshed.lock().expect("slot"), None);
    assert!(!host.board_action("rotate", None));
    assert!(!host.board_mix());
    assert!(!host.board_set_mix(true, Box::new(|_| panic!("never queued"))));
    assert_eq!(host.mcp_status(), (false, 47291, 0));
    assert!(!host.configure_mcp(true, 47291, false));
    assert_eq!(host.mcp_token(), None);
    assert_eq!(host.token_rows(), (Vec::new(), false));
}
