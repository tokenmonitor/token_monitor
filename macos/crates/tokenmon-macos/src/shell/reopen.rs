//! Opening TokenMon again while it runs: a click on its Dock icon (pinned or
//! shown), a double click in Finder or Launchpad, Spotlight, or `open -a`
//! sends the running app a "reopen application" Apple event. AppKit would pass
//! it to an app delegate that TokenMon does not have, so nothing happened;
//! this handler opens the panel instead.
#![allow(unsafe_code)]

use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};

/// `kCoreEventClass` ('aevt').
const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
/// `kAEReopenApplication` ('rapp').
const REOPEN_APPLICATION: u32 = u32::from_be_bytes(*b"rapp");

/// What the handler calls.
pub struct ReopenIvars {
    on_reopen: Rc<dyn Fn()>,
}

define_class!(
    /// Receives the reopen Apple event.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TMReopenHandler"]
    #[ivars = ReopenIvars]
    pub struct ReopenHandler;

    impl ReopenHandler {
        #[unsafe(method(handleReopen:withReplyEvent:))]
        fn handle_reopen(&self, _event: Option<&AnyObject>, _reply: Option<&AnyObject>) {
            (self.ivars().on_reopen)();
        }
    }
);

/// Installs `on_reopen` as the app's reopen handler. Keep the returned object
/// alive for as long as the handler should run: the event manager does not
/// retain it.
pub fn install(mtm: MainThreadMarker, on_reopen: Rc<dyn Fn()>) -> Option<Retained<ReopenHandler>> {
    let handler = mtm
        .alloc::<ReopenHandler>()
        .set_ivars(ReopenIvars { on_reopen });
    // SAFETY: `-[NSObject init]` on a freshly allocated object with its ivars set.
    let handler: Retained<ReopenHandler> = unsafe { msg_send![super(handler), init] };
    let class = AnyClass::get(c"NSAppleEventManager")?;
    // SAFETY: `+[NSAppleEventManager sharedAppleEventManager]` takes no
    // arguments and returns the shared manager.
    let manager: Option<Retained<AnyObject>> = unsafe { msg_send![class, sharedAppleEventManager] };
    let manager = manager?;
    // SAFETY: the selector names a method of `handler` taking two object
    // arguments (the event and the reply), as the event manager calls it; the
    // class and ID are FourCharCodes passed as `AEEventClass`/`AEEventID`
    // (UInt32). `handler` outlives the registration because the caller keeps
    // it for the app's lifetime.
    unsafe {
        let _: () = msg_send![
            &*manager,
            setEventHandler: &*handler,
            andSelector: sel!(handleReopen:withReplyEvent:),
            forEventClass: CORE_EVENT_CLASS,
            andEventID: REOPEN_APPLICATION
        ];
    }
    Some(handler)
}
