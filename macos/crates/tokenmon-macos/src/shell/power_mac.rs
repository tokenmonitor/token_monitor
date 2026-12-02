//! Sleep, wake and network reachability for the shared `SystemWakeGate`:
//! `NSWorkspace` sleep and wake notifications, and a Network framework path
//! monitor, as the Swift app's `SystemWakeGate` observes them.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::Arc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{NSNotification, NSObjectProtocol};
use tokenmon_platform::power::{SystemEventSink, SystemEventSource};

type Observer = Retained<ProtocolObject<dyn NSObjectProtocol>>;

/// `nw_path_status_satisfied`.
const PATH_SATISFIED: i32 = 1;

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_path_monitor_create() -> *mut c_void;
    fn nw_path_monitor_set_queue(monitor: *mut c_void, queue: *mut c_void);
    fn nw_path_monitor_set_update_handler(
        monitor: *mut c_void,
        handler: &block2::DynBlock<dyn Fn(*mut c_void)>,
    );
    fn nw_path_monitor_start(monitor: *mut c_void);
    fn nw_path_get_status(path: *mut c_void) -> i32;
}

unsafe extern "C" {
    static _dispatch_main_q: c_void;
}

/// Delivers sleep, wake and path changes to a sink. Lives for the whole run.
#[derive(Default)]
pub struct MacEventSource {
    observers: RefCell<Vec<Observer>>,
    monitor: RefCell<Option<NonNull<c_void>>>,
}

impl MacEventSource {
    /// A source that has not started.
    pub fn new() -> Self {
        Self::default()
    }

    fn observe(
        &self,
        name: &objc2_foundation::NSNotificationName,
        sink: &Arc<dyn SystemEventSink>,
        event: fn(&dyn SystemEventSink),
    ) {
        let sink = Arc::clone(sink);
        let block = RcBlock::new(move |_note: NonNull<NSNotification>| event(sink.as_ref()));
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: the observer runs on the posting (main) thread and only
        // calls into the sink, which is thread-safe.
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        self.observers.borrow_mut().push(token);
    }

    fn start_path_monitor(&self, sink: Arc<dyn SystemEventSink>) {
        let handler = RcBlock::new(move |path: *mut c_void| {
            // SAFETY: the monitor passes a live path for the duration of the call.
            let satisfied =
                !path.is_null() && unsafe { nw_path_get_status(path) } == PATH_SATISFIED;
            sink.path_changed(satisfied);
        });
        // SAFETY: a fresh monitor on the main queue; the handler block is
        // copied by the call, and the monitor is kept for the whole run.
        unsafe {
            let monitor = nw_path_monitor_create();
            let Some(monitor) = NonNull::new(monitor) else {
                return;
            };
            nw_path_monitor_set_update_handler(monitor.as_ptr(), &handler);
            nw_path_monitor_set_queue(
                monitor.as_ptr(),
                (&raw const _dispatch_main_q).cast_mut().cast(),
            );
            nw_path_monitor_start(monitor.as_ptr());
            *self.monitor.borrow_mut() = Some(monitor);
        }
    }
}

impl SystemEventSource for MacEventSource {
    fn start(&self, sink: Arc<dyn SystemEventSink>) {
        // SAFETY: AppKit's notification name constants.
        let (sleep, wake) = unsafe {
            (
                NSWorkspaceWillSleepNotification,
                NSWorkspaceDidWakeNotification,
            )
        };
        self.observe(sleep, &sink, |s| s.system_will_sleep());
        self.observe(wake, &sink, |s| s.system_did_wake());
        self.start_path_monitor(sink);
    }
}
