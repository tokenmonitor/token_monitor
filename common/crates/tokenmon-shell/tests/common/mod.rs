//! A headless Slint platform for the shell's tests. Work posted to the event
//! loop waits until the test runs it, on the thread that posted it.

use std::rc::Rc;
use std::sync::{Mutex, Once};
use std::thread::ThreadId;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, WindowAdapter};

type Posted = (ThreadId, Box<dyn FnOnce() + Send>);

static POSTED: Mutex<Vec<Posted>> = Mutex::new(Vec::new());
static ENDED: Mutex<Vec<ThreadId>> = Mutex::new(Vec::new());

struct TestPlatform {
    /// Whether this one supplies the process's event loop proxy.
    proxy: bool,
}

impl Platform for TestPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }

    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        self.proxy
            .then(|| Box::new(Queue) as Box<dyn EventLoopProxy>)
    }
}

struct Queue;

impl EventLoopProxy for Queue {
    fn quit_event_loop(&self) -> Result<(), slint::EventLoopError> {
        ENDED.lock().unwrap().push(std::thread::current().id());
        Ok(())
    }

    fn invoke_from_event_loop(
        &self,
        event: Box<dyn FnOnce() + Send>,
    ) -> Result<(), slint::EventLoopError> {
        POSTED
            .lock()
            .unwrap()
            .push((std::thread::current().id(), event));
        Ok(())
    }
}

/// Gives this test thread windows that need no display.
pub fn headless() {
    static FIRST: Once = Once::new();
    let set = |proxy| {
        // Refused on a thread that already has its platform.
        let _ = slint::platform::set_platform(Box::new(TestPlatform { proxy }));
    };
    // Slint keeps the platform per thread but the event loop proxy once per
    // process, and refuses a platform that brings a second one.
    FIRST.call_once(|| set(true));
    set(false);
}

/// Runs what this thread posted to the event loop, then the due timers.
#[allow(dead_code)]
pub fn run_posted() {
    let me = std::thread::current().id();
    let mine: Vec<Posted> = {
        let mut all = POSTED.lock().unwrap();
        let (mine, rest) = all.drain(..).partition(|(id, _)| *id == me);
        *all = rest;
        mine
    };
    for (_, event) in mine {
        event();
    }
    slint::platform::update_timers_and_animations();
}

/// How often this thread ended the event loop.
#[allow(dead_code)]
pub fn loop_ends() -> usize {
    let me = std::thread::current().id();
    ENDED.lock().unwrap().iter().filter(|id| **id == me).count()
}
