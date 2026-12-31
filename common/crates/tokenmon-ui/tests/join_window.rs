//! The join sheet hands the user's choices to its caller and shows each
//! outcome.
#![allow(missing_docs, clippy::unwrap_used)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, WindowAdapter};
use slint::{ComponentHandle, EventLoopError};
use tokenmon_ui::join::{JoinChoice, JoinOutcome, JoinReply, open, window};

type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Mutex<Vec<Job>> = Mutex::new(Vec::new());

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

/// Set while the windowing backend refuses to make windows.
static NO_WINDOWS: AtomicBool = AtomicBool::new(false);
static WINDOWS_MADE: AtomicUsize = AtomicUsize::new(0);

struct TestPlatform;

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        if NO_WINDOWS.load(Ordering::SeqCst) {
            return Err("no display".into());
        }
        WINDOWS_MADE.fetch_add(1, Ordering::SeqCst);
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxy))
    }
}

fn deliver() {
    let jobs = std::mem::take(&mut *QUEUE.lock().expect("queue"));
    for job in jobs {
        job();
    }
}

/// One test: the Slint platform is per process.
/// Asks for the sheet. Every request goes through here, so they all run the
/// same copy of `open`.
fn request_sheet() {
    assert!(open("ab12".to_owned(), true, |_, _| {}, || {}));
    deliver();
}

#[test]
fn the_sheet_reports_choices_and_shows_outcomes() {
    slint::platform::set_platform(Box::new(TestPlatform)).unwrap();
    let asked = Arc::new(Mutex::new(Vec::<(JoinChoice, Option<JoinReply>)>::new()));
    let rows = Rc::new(Cell::new(0));
    let (seen, count) = (asked.clone(), rows.clone());
    let sheet = window(
        "c8f395b38dc8acfe0123",
        false,
        move |choice, reply| seen.lock().unwrap().push((choice, Some(reply))),
        move || count.set(count.get() + 1),
    )
    .unwrap();
    assert_eq!(sheet.get_short_id().as_str(), "c8f395b38dc8acfe");
    assert!(sheet.get_include_today() && !sheet.get_show_mix());

    for (outcome, joined, problem) in [
        (JoinOutcome::BadNickname, false, true),
        (JoinOutcome::KeyFailed, false, true),
        (JoinOutcome::ProfileFailed, true, true),
        (JoinOutcome::Joined, true, false),
    ] {
        sheet.set_joined(false);
        sheet.set_nickname("  fern ".into());
        sheet.invoke_join();
        assert!(sheet.get_busy());
        let (choice, reply) = asked.lock().unwrap().pop().unwrap();
        assert_eq!(
            choice,
            JoinChoice {
                nickname: "fern".into(),
                include_today: true,
                show_mix: false,
            }
        );
        reply.unwrap()(outcome);
        deliver();
        assert!(!sheet.get_busy());
        assert_eq!(sheet.get_joined(), joined, "{outcome:?}");
        assert_eq!(!sheet.get_problem().is_empty(), problem, "{outcome:?}");
    }
    sheet.invoke_see_row();
    assert_eq!(rows.get(), 1);
    for close in [true, false] {
        sheet.show().unwrap();
        if close {
            sheet.invoke_back();
        } else {
            sheet.invoke_done();
        }
        assert!(!sheet.window().is_visible());
    }

    // A request while no window can be made leaves nothing behind, so the
    // next one shows the sheet.
    NO_WINDOWS.store(true, Ordering::SeqCst);
    let made = WINDOWS_MADE.load(Ordering::SeqCst);
    request_sheet();
    assert_eq!(WINDOWS_MADE.load(Ordering::SeqCst), made);
    NO_WINDOWS.store(false, Ordering::SeqCst);
    request_sheet();
    assert_eq!(WINDOWS_MADE.load(Ordering::SeqCst), made + 1);

    // A second request raises the sheet that is already open.
    request_sheet();
    assert_eq!(WINDOWS_MADE.load(Ordering::SeqCst), made + 1);
}
