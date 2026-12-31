//! The leaderboard controls of Settings report through the event loop: the
//! outcome of sending today's totals, the profile request and the standings
//! refresh each reach the window, and a stale answer is ignored.
#![allow(missing_docs, clippy::unwrap_used)]

mod common;

use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use slint::EventLoopError;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, WindowAdapter};
use tokenmon_ui::settings::SettingsViewModel;
use tokenmon_ui::settings::bind::create_settings_window;
use tokenmon_ui::settings::model::ReportOutcome;

type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Mutex<Vec<Job>> = Mutex::new(Vec::new());

/// Queues what the window schedules on the event loop, so a test decides when
/// the answer arrives.
struct Proxy;

impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        Ok(())
    }

    fn invoke_from_event_loop(&self, event: Job) -> Result<(), EventLoopError> {
        QUEUE.lock().expect("queue").push(event);
        Ok(())
    }
}

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxy))
    }
}

/// Runs everything the window scheduled since the last call.
fn deliver() {
    let jobs = std::mem::take(&mut *QUEUE.lock().expect("queue"));
    for job in jobs {
        job();
    }
}

/// One test: the Slint platform is per process.
#[test]
fn test_board_callbacks_report_through_the_event_loop() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let f = common::fixture(None);
    *f.host.board.lock().unwrap() = (true, "ab12cd34".to_owned());
    f.host.board_interval.store(15, Ordering::SeqCst);
    let vm = Arc::new(SettingsViewModel::new(
        f.settings.clone(),
        f.host.clone(),
        f.dialog.clone(),
    ));
    let w = create_settings_window(vm).unwrap();
    assert!(w.get_board_enabled());
    assert_eq!(w.get_board_id().as_str(), "ab12cd34");
    assert_eq!(w.get_board_interval(), 2);

    // Sending today's totals: every outcome has its own wording, a declined
    // prompt says nothing, and a second click while one is pending is ignored.
    for (outcome, wording) in [
        (ReportOutcome::Queued, "Report queued"),
        (ReportOutcome::Empty, "No usage data yet."),
        (ReportOutcome::Unavailable, "Leaderboard unavailable"),
        (
            ReportOutcome::Rejected(503),
            "Usage request failed (HTTP 503).",
        ),
    ] {
        *f.host.send_outcome.lock().unwrap() = Some(outcome);
        w.invoke_board_send();
        assert!(w.get_sending());
        deliver();
        assert!(!w.get_sending());
        assert_eq!(w.get_send_status().as_str(), wording);
    }
    *f.host.send_outcome.lock().unwrap() = Some(ReportOutcome::Cancelled);
    w.invoke_board_send();
    deliver();
    assert!(!w.get_sending());
    assert_eq!(w.get_send_status().as_str(), "");
    w.set_sending(true);
    *f.host.send_outcome.lock().unwrap() = Some(ReportOutcome::Queued);
    w.invoke_board_send();
    deliver();
    assert!(w.get_sending(), "a pending report ignores another click");
    w.set_sending(false);

    // An answer for an identity that is no longer shown is dropped.
    *f.host.send_outcome.lock().unwrap() = Some(ReportOutcome::Queued);
    w.invoke_board_send();
    w.set_board_id("other".into());
    deliver();
    assert!(w.get_sending());
    w.set_sending(false);
    w.set_board_id("ab12cd34".into());

    // Nor is one that arrives after sharing was switched off.
    *f.host.send_outcome.lock().unwrap() = Some(ReportOutcome::Queued);
    w.invoke_board_send();
    *f.host.board.lock().unwrap() = (false, "ab12cd34".to_owned());
    w.invoke_board_action("off".into());
    deliver();
    assert!(!w.get_sending());
    assert_eq!(w.get_send_status().as_str(), "");
    *f.host.board.lock().unwrap() = (true, "ab12cd34".to_owned());
    w.invoke_board_action("on".into());

    // Sharing off: nothing is sent.
    w.set_board_enabled(false);
    *f.host.send_outcome.lock().unwrap() = Some(ReportOutcome::Queued);
    w.invoke_board_send();
    assert!(!w.get_sending());
    w.set_board_enabled(true);

    // The model mix switch ends on what the host holds, whatever was asked.
    for accepted in [false, true] {
        *f.host.mix_accepts.lock().unwrap() = (true, accepted);
        w.set_board_mix(true);
        w.invoke_board_set_mix(true);
        assert!(w.get_board_mix_busy());
        deliver();
        assert!(!w.get_board_mix_busy());
        assert_eq!(w.get_board_mix(), accepted);
        assert_eq!(w.get_profile_state(), if accepted { 0 } else { 3 });
    }

    // A change that cannot be signed leaves the switch where it was.
    *f.host.mix_accepts.lock().unwrap() = (false, false);
    w.set_board_mix(false);
    w.invoke_board_set_mix(false);
    assert!(!w.get_board_mix_busy());
    assert!(w.get_board_error());
    w.set_board_error(false);

    // Profile request: queued and rejected requests move the state, a request
    // in flight is not repeated, and a stale answer changes nothing.
    *f.host.profile.lock().unwrap() = (true, true);
    w.invoke_board_profile("fox".into());
    assert_eq!(w.get_profile_state(), 1);
    deliver();
    assert_eq!(w.get_profile_state(), 2);
    *f.host.profile.lock().unwrap() = (true, false);
    w.invoke_board_profile("fox".into());
    deliver();
    assert_eq!(w.get_profile_state(), 3);
    w.set_profile_state(1);
    w.invoke_board_profile("fox".into());
    assert_eq!(
        w.get_profile_state(),
        1,
        "a request in flight is not repeated"
    );
    w.set_profile_state(0);
    w.invoke_board_profile("fox".into());
    w.set_board_id("other".into());
    deliver();
    assert_eq!(w.get_profile_state(), 1);
    w.set_board_id("ab12cd34".into());

    // Standings refresh: a result or "unavailable", ignored while busy, while
    // sharing is off, and when the answer is stale.
    *f.host.refresh_result.lock().unwrap() = Some("Total tokens: place 3 of 40".to_owned());
    w.invoke_board_refresh();
    assert!(w.get_board_busy());
    deliver();
    assert!(!w.get_board_busy());
    assert_eq!(w.get_board_result().as_str(), "Total tokens: place 3 of 40");
    *f.host.refresh_result.lock().unwrap() = None;
    w.invoke_board_refresh();
    deliver();
    assert_eq!(w.get_board_result().as_str(), "Leaderboard unavailable");
    w.set_board_busy(true);
    w.set_board_result("kept".into());
    w.invoke_board_refresh();
    deliver();
    assert_eq!(w.get_board_result().as_str(), "kept");
    w.set_board_busy(false);
    w.invoke_board_refresh();
    w.set_board_enabled(false);
    deliver();
    assert!(
        w.get_board_busy(),
        "an answer after sharing was switched off is dropped"
    );
    w.set_board_busy(false);
    w.set_board_enabled(true);
    *f.host.refresh_result.lock().unwrap() = Some("Total tokens: place 3 of 40".to_owned());
    w.invoke_board_refresh();
    *f.host.board.lock().unwrap() = (true, "ef56ab78".to_owned());
    w.invoke_board_action("rotate".into());
    deliver();
    assert!(!w.get_board_busy());
    assert_eq!(
        w.get_board_result().as_str(),
        "",
        "standings for another identity are dropped"
    );
    *f.host.board.lock().unwrap() = (true, "ab12cd34".to_owned());
    w.invoke_board_action("rotate".into());

    // Sharing switched off by the host under the same identity clears what was
    // said while it was on.
    w.set_send_status("Report queued".into());
    w.set_board_result("Total tokens: place 3 of 40".into());
    *f.host.board.lock().unwrap() = (false, "ab12cd34".to_owned());
    w.invoke_board_action("off".into());
    assert!(!w.get_board_enabled());
    assert_eq!(w.get_board_id().as_str(), "ab12cd34");
    assert_eq!(w.get_send_status().as_str(), "");
    assert_eq!(w.get_board_result().as_str(), "");
    *f.host.board.lock().unwrap() = (true, "ab12cd34".to_owned());
    w.invoke_board_action("on".into());

    // Consent actions rebuild the board state from the host and flag a failure.
    f.host.action_ok.store(true, Ordering::SeqCst);
    f.host.board_interval.store(30, Ordering::SeqCst);
    w.set_board_confirm("rotate".into());
    w.invoke_board_action("rotate".into());
    assert!(!w.get_board_error());
    assert_eq!(w.get_board_confirm().as_str(), "");
    assert_eq!(w.get_board_interval(), 1);
    f.host.board_interval.store(0, Ordering::SeqCst);
    *f.host.board.lock().unwrap() = (false, String::new());
    w.invoke_board_action("off".into());
    assert!(!w.get_board_enabled());
    assert_eq!(w.get_board_interval(), 0);
    assert_eq!(w.get_send_status().as_str(), "");
}
