//! A question asked from a background task shows a dialog whose answer is yes
//! only when the user chooses it.
#![allow(missing_docs)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Key, Platform, WindowAdapter, WindowEvent};
use slint::{EventLoopError, SharedString};
use tokenmon_ui::dialog::ask_async;

type Job = Box<dyn FnOnce() + Send>;
static QUEUE: Mutex<Vec<Job>> = Mutex::new(Vec::new());

thread_local! {
    static NOW: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    static WINDOWS: RefCell<Vec<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(Vec::new()) };
    static NO_WINDOWS: Cell<bool> = const { Cell::new(false) };
}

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
        if NO_WINDOWS.get() {
            return Err("no display".into());
        }
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        WINDOWS.with_borrow_mut(|all| all.push(window.clone()));
        Ok(window)
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxy))
    }

    fn duration_since_start(&self) -> Duration {
        NOW.get()
    }
}

/// Lets `time` pass and runs what became due.
fn pass(time: Duration) {
    NOW.set(NOW.get() + time);
    slint::platform::update_timers_and_animations();
}

/// Asks and returns the answers as they arrive. Every question goes through
/// here, so they all run the same copy of `ask_async`.
fn request() -> Arc<Mutex<Vec<bool>>> {
    let answers = Arc::new(Mutex::new(Vec::new()));
    let given = Arc::clone(&answers);
    ask_async("Change the profile?".into(), move |ok| {
        given.lock().expect("answers").push(ok);
    });
    let jobs = std::mem::take(&mut *QUEUE.lock().expect("queue"));
    for job in jobs {
        job();
    }
    answers
}

/// Asks, and returns the dialog that opened with its answers.
fn ask() -> (Rc<MinimalSoftwareWindow>, Arc<Mutex<Vec<bool>>>) {
    let answers = request();
    let window = WINDOWS
        .with_borrow(|all| all.last().cloned())
        .expect("a dialog");
    window.dispatch_event(WindowEvent::WindowActiveChanged(true));
    (window, answers)
}

fn press(window: &MinimalSoftwareWindow, key: Key) {
    let text: SharedString = key.into();
    window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window.dispatch_event(WindowEvent::KeyReleased { text });
}

fn read(answers: &Mutex<Vec<bool>>) -> Vec<bool> {
    answers.lock().expect("answers").clone()
}

/// Yes answers true and Cancel, closing and a minute of silence answer false,
/// each once, with the dialog then gone. Without a window there is no answer.
/// One test: Slint platform state is per process.
#[test]
fn test_only_a_chosen_yes_authorizes() {
    slint::platform::set_platform(Box::new(TestPlatform)).expect("platform");

    // Cancel is the first button the keyboard reaches, Yes the second.
    for (tabs, expected) in [(1, false), (2, true)] {
        let (window, answers) = ask();
        assert!(window.window().is_visible());
        for _ in 0..tabs {
            press(&window, Key::Tab);
        }
        press(&window, Key::Space);
        assert_eq!(read(&answers), [expected]);
        assert!(!window.window().is_visible());
        pass(Duration::from_secs(61));
        assert_eq!(read(&answers), [expected]);
    }

    let (window, answers) = ask();
    window.dispatch_event(WindowEvent::CloseRequested);
    assert_eq!(read(&answers), [false]);
    assert!(!window.window().is_visible());

    pass(Duration::from_secs(61));
    let (window, answers) = ask();
    pass(Duration::from_secs(59));
    assert_eq!(read(&answers), [false; 0]);
    assert!(window.window().is_visible());
    pass(Duration::from_secs(2));
    assert_eq!(read(&answers), [false]);
    assert!(!window.window().is_visible());

    NO_WINDOWS.set(true);
    let shown = WINDOWS.with_borrow(Vec::len);
    let answers = request();
    pass(Duration::from_secs(61));
    assert_eq!(WINDOWS.with_borrow(Vec::len), shown);
    assert_eq!(read(&answers), [false; 0]);
}
