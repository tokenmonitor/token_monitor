//! The web sign-in window on macOS: an `NSWindow` holding a `WKWebView`,
//! driven by the portable `SignInMachine` of `tokenmon_platform::webauth`.
//!
//! This is a thin adapter, like the WebView2 one on Windows. It turns WebKit
//! and AppKit callbacks into machine [`Input`]s and performs the machine's
//! [`Action`]s; it makes no sign-in decisions of its own.
//!
//! Each window uses a non-persistent `WKWebsiteDataStore`, so cookies live in
//! memory only and disappear with the window. Provider pages never reach app
//! internals: there is no script bridge, navigation is limited to the
//! provider's and its identity hosts over https, and a certificate error is
//! never bypassed.

#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ptr::NonNull;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType, NSBezelStyle, NSButton, NSFont,
    NSMenu, NSMenuItem, NSTextField, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{
    NSArray, NSHTTPCookie, NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString,
    NSURL, NSURLRequest,
};
use objc2_web_kit::{
    WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKUIDelegate,
    WKWebView, WKWebViewConfiguration, WKWebsiteDataStore, WKWindowFeatures,
};
use tokenmon_platform::webauth::cookies::WebCookie;
use tokenmon_platform::webauth::gate::NavigationPolicy;
use tokenmon_platform::webauth::nav::NavSnapshot;
use tokenmon_platform::webauth::{
    Action, Input, SignInConfig, SignInDelegate, SignInMachine, TimerId, ViewKind, ViewModel,
    WebAuthError, WebAuthHost,
};

/// Content size of the sign-in window, in points.
const WINDOW_SIZE: (f64, f64) = (920.0, 700.0);
/// Height of the title and status header.
const HEADER_HEIGHT: f64 = 56.0;
/// Height of the navigation bar under the header.
const NAV_HEIGHT: f64 = 40.0;
/// Height of the footer holding the Finish and Cancel buttons.
const FOOTER_HEIGHT: f64 = 52.0;
/// Gap around controls.
const PAD: f64 = 12.0;

thread_local! {
    /// The open sign-in windows by provider slug (main thread only).
    static WINDOWS: RefCell<HashMap<String, Rc<Session>>> = RefCell::new(HashMap::new());
}

/// Opens provider sign-in windows with WebKit.
#[derive(Debug, Default)]
pub struct MacWebAuthHost;

impl MacWebAuthHost {
    /// A host. Windows are created on the main thread.
    pub fn new() -> Self {
        Self
    }
}

impl WebAuthHost for MacWebAuthHost {
    fn open(
        &self,
        config: SignInConfig,
        delegate: Arc<dyn SignInDelegate>,
    ) -> Result<(), WebAuthError> {
        if config.start_url == "about:blank"
            || !NavigationPolicy::from_config(&config).allows(&config.start_url)
        {
            return Err(WebAuthError::InvalidConfig(
                "start URL must be https on a provider or identity host".into(),
            ));
        }
        if let Some(mtm) = MainThreadMarker::new() {
            return open_on_main(mtm, &config, &delegate);
        }
        slint::invoke_from_event_loop(move || {
            if let Some(mtm) = MainThreadMarker::new()
                && let Err(e) = open_on_main(mtm, &config, &delegate)
            {
                tracing::warn!(error = %e, "sign-in window could not open");
            }
        })
        .map_err(|e| WebAuthError::BrowserUnavailable(e.to_string()))
    }

    fn sign_out(&self, provider_slug: &str) {
        let slug = provider_slug.to_owned();
        let close = move || {
            let session = WINDOWS.with(|w| w.borrow().get(&slug).cloned());
            if let Some(s) = session {
                s.window.close();
            }
        };
        if MainThreadMarker::new().is_some() {
            close();
        } else {
            let _ = slint::invoke_from_event_loop(close);
        }
    }
}

fn open_on_main(
    mtm: MainThreadMarker,
    config: &SignInConfig,
    delegate: &Arc<dyn SignInDelegate>,
) -> Result<(), WebAuthError> {
    let existing = WINDOWS.with(|w| w.borrow().get(&config.provider_slug).cloned());
    if let Some(session) = existing {
        session.focus(mtm);
        return Ok(());
    }
    let session = Session::build(mtm, config, Arc::clone(delegate))?;
    WINDOWS.with(|w| {
        w.borrow_mut()
            .insert(config.provider_slug.clone(), Rc::clone(&session));
    });
    session.start(mtm, &config.start_url);
    Ok(())
}

struct ControllerIvars {
    session: RefCell<Weak<Session>>,
}

define_class!(
    /// Receives the window's button actions and the web views' delegate calls.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TMSignInController"]
    #[ivars = ControllerIvars]
    struct Controller;

    impl Controller {
        #[unsafe(method(backClicked:))]
        fn back_clicked(&self, _sender: Option<&AnyObject>) {
            self.with_session(|s| s.dispatch(Input::BackClicked));
        }

        #[unsafe(method(forwardClicked:))]
        fn forward_clicked(&self, _sender: Option<&AnyObject>) {
            self.with_session(|s| {
                if let Some(v) = s.active_view() {
                    // SAFETY: a live web view on the main thread.
                    unsafe { v.goForward() };
                }
            });
        }

        #[unsafe(method(reloadClicked:))]
        fn reload_clicked(&self, _sender: Option<&AnyObject>) {
            self.with_session(|s| {
                if let Some(v) = s.active_view() {
                    // SAFETY: a live web view on the main thread.
                    unsafe {
                        if v.isLoading() {
                            v.stopLoading();
                        } else {
                            v.reload();
                        }
                    }
                }
            });
        }

        #[unsafe(method(closePopupClicked:))]
        fn close_popup_clicked(&self, _sender: Option<&AnyObject>) {
            self.with_session(|s| s.dispatch(Input::ClosePopupClicked));
        }

        #[unsafe(method(finishClicked:))]
        fn finish_clicked(&self, _sender: Option<&AnyObject>) {
            self.with_session(|s| s.dispatch(Input::FinishClicked));
        }

        #[unsafe(method(cancelClicked:))]
        fn cancel_clicked(&self, _sender: Option<&AnyObject>) {
            self.with_session(|s| s.dispatch(Input::CancelClicked));
        }
    }

    unsafe impl NSObjectProtocol for Controller {}

    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            self.with_session(Session::on_closed);
        }
    }

    unsafe impl WKNavigationDelegate for Controller {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(
            &self,
            _web_view: &WKWebView,
            action: &WKNavigationAction,
            handler: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // SAFETY: a live navigation action handed to this callback.
            let url = unsafe { action.request().URL() }
                .and_then(|u| u.absoluteString())
                .map(|s| s.to_string())
                .unwrap_or_default();
            // A new-window request has no target frame; a frame inside a page
            // is not the page itself (see `NavigationPolicy::allows_frame`).
            // SAFETY: the target frame of a live navigation action.
            let is_main_frame = unsafe { action.targetFrame() }
                .is_none_or(|frame| unsafe { frame.isMainFrame() });
            let session = self.ivars().session.borrow().upgrade();
            let allowed = session
                .as_ref()
                .is_some_and(|s| s.nav.allows_frame(&url, is_main_frame));
            if let Some(s) = session.filter(|_| !allowed && is_main_frame) {
                s.report_refused(&url);
            }
            handler.call((if allowed {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn did_start(&self, _web_view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.with_session(Session::publish_snapshot);
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, _web_view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.with_session(Session::publish_snapshot);
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, web_view: &WKWebView, _navigation: Option<&WKNavigation>) {
            let url = view_url(web_view);
            self.with_session(|s| {
                let view = s.kind_of(web_view);
                if let Some(url) = url {
                    s.dispatch(Input::NavigationFinished { view, url });
                }
                s.publish_snapshot();
            });
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn did_fail(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            _error: &AnyObject,
        ) {
            self.with_session(Session::publish_snapshot);
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn did_fail_provisional(
            &self,
            _web_view: &WKWebView,
            _navigation: Option<&WKNavigation>,
            _error: &AnyObject,
        ) {
            self.with_session(Session::publish_snapshot);
        }
    }

    unsafe impl WKUIDelegate for Controller {
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_web_view(
            &self,
            _web_view: &WKWebView,
            configuration: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            self.popup_for(configuration, action)
        }

        #[unsafe(method(webViewDidClose:))]
        fn web_view_did_close(&self, web_view: &WKWebView) {
            self.with_session(|s| s.close_popup_view(web_view));
        }
    }
);

impl Controller {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ControllerIvars {
            session: RefCell::new(Weak::new()),
        });
        // SAFETY: `NSObject`'s designated initializer.
        unsafe { msg_send![super(this), init] }
    }

    /// The popup view for a `window.open` the navigation policy allows.
    fn popup_for(
        &self,
        configuration: &WKWebViewConfiguration,
        action: &WKNavigationAction,
    ) -> Option<Retained<WKWebView>> {
        // SAFETY: a live navigation action handed to this callback.
        let url = unsafe { action.request().URL() }
            .and_then(|u| u.absoluteString())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let session = self.ivars().session.borrow().upgrade()?;
        if !session.nav.allows(&url) {
            session.report_refused(&url);
            return None;
        }
        Some(session.open_popup(self.mtm(), configuration))
    }

    fn with_session(&self, f: impl FnOnce(&Rc<Session>)) {
        let session = self.ivars().session.borrow().upgrade();
        if let Some(s) = session {
            f(&s);
        }
    }
}

fn view_url(view: &WKWebView) -> Option<String> {
    // SAFETY: a live web view on the main thread.
    unsafe { view.URL() }
        .and_then(|u| u.absoluteString())
        .map(|s| s.to_string())
}

/// The controls of the window's chrome.
struct Controls {
    title: Retained<NSTextField>,
    status: Retained<NSTextField>,
    address: Retained<NSTextField>,
    back: Retained<NSButton>,
    forward: Retained<NSButton>,
    reload: Retained<NSButton>,
    close_popup: Retained<NSButton>,
    finish: Retained<NSButton>,
}

/// One open sign-in window and the machine that drives it.
struct Session {
    machine: RefCell<SignInMachine>,
    queue: RefCell<VecDeque<Input>>,
    busy: Cell<bool>,
    delegate: Arc<dyn SignInDelegate>,
    nav: NavigationPolicy,
    window: Retained<NSWindow>,
    body: Retained<NSView>,
    controls: Controls,
    controller: Retained<Controller>,
    data_store: Retained<WKWebsiteDataStore>,
    main: RefCell<Option<Retained<WKWebView>>>,
    popups: RefCell<Vec<Retained<WKWebView>>>,
    timers: RefCell<HashMap<TimerId, slint::Timer>>,
    slug: String,
    closed_notified: Cell<bool>,
}

fn label(mtm: MainThreadMarker, text: &str, size: f64, bold: bool) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    let font = if bold {
        NSFont::boldSystemFontOfSize(size)
    } else {
        NSFont::systemFontOfSize(size)
    };
    field.setFont(Some(&font));
    field
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    controller: &Controller,
    action: objc2::runtime::Sel,
) -> Retained<NSButton> {
    // SAFETY: `action` is implemented by `Controller`, which the session keeps alive.
    let b = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(controller),
            Some(action),
            mtm,
        )
    };
    b.setBezelStyle(NSBezelStyle::Push);
    b
}

fn frame(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

impl Session {
    fn build(
        mtm: MainThreadMarker,
        config: &SignInConfig,
        delegate: Arc<dyn SignInDelegate>,
    ) -> Result<Rc<Self>, WebAuthError> {
        let controller = Controller::new(mtm);
        let (w, h) = WINDOW_SIZE;
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        // SAFETY: the designated initializer, on the main thread.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame(0.0, 0.0, w, h),
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the window is kept alive by the session, not by AppKit.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(&config.title));
        window.setMinSize(NSSize::new(
            f64::from(tokenmon_platform::webauth::config::WINDOW_MIN_SIZE.0),
            f64::from(tokenmon_platform::webauth::config::WINDOW_MIN_SIZE.1),
        ));
        window.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
        let content = window.contentView().ok_or_else(|| {
            WebAuthError::BrowserUnavailable("the sign-in window has no content view".into())
        })?;

        let top =
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin;
        let title = label(mtm, &config.title, 16.0, true);
        title.setFrame(frame(PAD, h - 28.0, w - 2.0 * PAD, 20.0));
        title.setAutoresizingMask(top);
        let status = label(mtm, &config.subtitle, 12.0, false);
        status.setFrame(frame(PAD, h - HEADER_HEIGHT + 2.0, w - 2.0 * PAD, 16.0));
        status.setAutoresizingMask(top);

        let nav_y = h - HEADER_HEIGHT - NAV_HEIGHT;
        let back = button(mtm, "\u{2039}", &controller, sel!(backClicked:));
        back.setFrame(frame(PAD, nav_y + 6.0, 36.0, 28.0));
        let forward = button(mtm, "\u{203A}", &controller, sel!(forwardClicked:));
        forward.setFrame(frame(PAD + 40.0, nav_y + 6.0, 36.0, 28.0));
        let reload = button(
            mtm,
            &tokenmon_core::tr!("Reload"),
            &controller,
            sel!(reloadClicked:),
        );
        reload.setFrame(frame(PAD + 80.0, nav_y + 6.0, 72.0, 28.0));
        let address = label(mtm, "", 12.0, false);
        address.setFrame(frame(
            PAD + 164.0,
            nav_y + 12.0,
            w - 2.0 * PAD - 164.0 - 130.0,
            16.0,
        ));
        address.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        let close_popup = button(
            mtm,
            &tokenmon_core::tr!("Close popup"),
            &controller,
            sel!(closePopupClicked:),
        );
        close_popup.setFrame(frame(w - PAD - 120.0, nav_y + 6.0, 120.0, 28.0));
        close_popup.setHidden(true);
        for v in [&back, &forward, &reload, &close_popup] {
            v.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinYMargin);
        }
        close_popup.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinYMargin | NSAutoresizingMaskOptions::ViewMinXMargin,
        );

        let finish = button(
            mtm,
            &tokenmon_core::tr!("Finish Sign-In"),
            &controller,
            sel!(finishClicked:),
        );
        finish.setFrame(frame(w - PAD - 100.0 - 8.0 - 140.0, 12.0, 140.0, 28.0));
        let cancel = button(
            mtm,
            &tokenmon_core::tr!("Cancel"),
            &controller,
            sel!(cancelClicked:),
        );
        cancel.setFrame(frame(w - PAD - 100.0, 12.0, 100.0, 28.0));
        let right_bottom =
            NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMaxYMargin;
        finish.setAutoresizingMask(right_bottom);
        cancel.setAutoresizingMask(right_bottom);

        let body_height = h - HEADER_HEIGHT - NAV_HEIGHT - FOOTER_HEIGHT;
        let body = NSView::initWithFrame(
            NSView::alloc(mtm),
            frame(0.0, FOOTER_HEIGHT, w, body_height),
        );
        body.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );

        for v in [&*title, &*status, &*address] {
            content.addSubview(v);
        }
        for v in [
            &*back,
            &*forward,
            &*reload,
            &*close_popup,
            &*finish,
            &*cancel,
        ] {
            content.addSubview(v);
        }
        content.addSubview(&body);

        // SAFETY: a non-persistent store, created on the main thread.
        let data_store = unsafe { WKWebsiteDataStore::nonPersistentDataStore(mtm) };

        let session = Rc::new(Self {
            machine: RefCell::new(SignInMachine::new(config)),
            queue: RefCell::new(VecDeque::new()),
            busy: Cell::new(false),
            delegate,
            nav: NavigationPolicy::from_config(config),
            window,
            body,
            controls: Controls {
                title,
                status,
                address,
                back,
                forward,
                reload,
                close_popup,
                finish,
            },
            controller,
            data_store,
            main: RefCell::new(None),
            popups: RefCell::new(Vec::new()),
            timers: RefCell::new(HashMap::new()),
            slug: config.provider_slug.clone(),
            closed_notified: Cell::new(false),
        });
        *session.controller.ivars().session.borrow_mut() = Rc::downgrade(&session);
        Ok(session)
    }

    /// A web view in this session's data store, filling the body.
    fn make_view(
        &self,
        mtm: MainThreadMarker,
        configuration: &WKWebViewConfiguration,
    ) -> Retained<WKWebView> {
        let bounds = self.body.bounds();
        // SAFETY: the designated initializer, on the main thread.
        let view = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), bounds, configuration)
        };
        // SAFETY: the controller outlives the view; both delegates are weak references.
        unsafe {
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*self.controller)));
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*self.controller)));
        }
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        self.body.addSubview(&view);
        view
    }

    fn start(self: &Rc<Self>, mtm: MainThreadMarker, start_url: &str) {
        // SAFETY: a fresh configuration on the main thread.
        let configuration = unsafe {
            let c = WKWebViewConfiguration::new(mtm);
            c.setWebsiteDataStore(&self.data_store);
            c.preferences()
                .setJavaScriptCanOpenWindowsAutomatically(true);
            c
        };
        let view = self.make_view(mtm, &configuration);
        *self.main.borrow_mut() = Some(view.clone());
        self.focus(mtm);
        self.dispatch(Input::Opened);
        self.apply_view(&self.machine.borrow().view_model());
        if let Some(url) = NSURL::URLWithString(&NSString::from_str(start_url)) {
            // SAFETY: a live web view and a valid request.
            unsafe { view.loadRequest(&NSURLRequest::requestWithURL(&url)) };
        }
    }

    fn focus(&self, mtm: MainThreadMarker) {
        ensure_edit_menu(mtm);
        self.window.center();
        super::dock::reveal(mtm);
        self.window.makeKeyAndOrderFront(None);
    }

    fn kind_of(&self, view: &WKWebView) -> ViewKind {
        let is_main = self
            .main
            .borrow()
            .as_ref()
            .is_some_and(|m| std::ptr::eq(&raw const **m, view));
        if is_main {
            ViewKind::Main
        } else {
            ViewKind::Popup
        }
    }

    fn active_view(&self) -> Option<Retained<WKWebView>> {
        self.popups
            .borrow()
            .last()
            .cloned()
            .or_else(|| self.main.borrow().clone())
    }

    fn open_popup(
        self: &Rc<Self>,
        mtm: MainThreadMarker,
        configuration: &WKWebViewConfiguration,
    ) -> Retained<WKWebView> {
        if let Some(below) = self.active_view() {
            below.setHidden(true);
        }
        let view = self.make_view(mtm, configuration);
        self.popups.borrow_mut().push(view.clone());
        self.dispatch(Input::PopupOpened);
        self.publish_snapshot();
        view
    }

    fn close_popup_view(self: &Rc<Self>, view: &WKWebView) {
        let removed = {
            let mut popups = self.popups.borrow_mut();
            let Some(pos) = popups
                .iter()
                .position(|p| std::ptr::eq(&raw const **p, view))
            else {
                return;
            };
            popups.remove(pos)
        };
        // SAFETY: a live web view on the main thread.
        unsafe { removed.stopLoading() };
        removed.removeFromSuperview();
        if let Some(below) = self.active_view() {
            below.setHidden(false);
        }
        self.dispatch(Input::PopupClosed);
        self.publish_snapshot();
    }

    fn close_top_popup(self: &Rc<Self>) {
        let top = self.popups.borrow().last().cloned();
        if let Some(top) = top {
            self.close_popup_view(&top);
        }
    }

    fn report_refused(self: &Rc<Self>, url: &str) {
        if let Some(host) = self.nav.refused_host(url) {
            self.dispatch(Input::NavigationRefused { host });
        }
    }

    fn publish_snapshot(self: &Rc<Self>) {
        let Some(view) = self.active_view() else {
            return;
        };
        // SAFETY: a live web view on the main thread.
        let snapshot = unsafe {
            NavSnapshot {
                can_go_back: view.canGoBack(),
                can_go_forward: view.canGoForward(),
                is_loading: view.isLoading(),
                current_url: view_url(&view),
            }
        };
        self.dispatch(Input::NavSnapshot(snapshot));
    }

    fn dispatch(self: &Rc<Self>, input: Input) {
        self.queue.borrow_mut().push_back(input);
        if self.busy.replace(true) {
            return;
        }
        loop {
            let next = self.queue.borrow_mut().pop_front();
            let Some(input) = next else { break };
            let actions = self.machine.borrow_mut().handle(input);
            for action in actions {
                self.execute(action);
            }
        }
        self.busy.set(false);
    }

    fn execute(self: &Rc<Self>, action: Action) {
        match action {
            Action::StartTimer { id, delay } => self.start_timer(id, delay),
            Action::CancelTimer(id) => {
                self.timers.borrow_mut().remove(&id);
            }
            Action::GoBack => {
                if let Some(v) = self.active_view() {
                    // SAFETY: a live web view on the main thread.
                    let _ = unsafe { v.goBack() };
                }
            }
            Action::ClosePopup => self.close_top_popup(),
            Action::ReadCookies => self.read_cookies(),
            Action::Adopt(captured) => {
                let result = self.delegate.adopt(captured);
                self.dispatch(Input::AdoptFinished(result));
            }
            Action::OnReturned(url) => self.delegate.on_returned(&url),
            Action::NotifyComplete => self.delegate.on_complete(),
            Action::CloseWindow => self.window.close(),
            Action::UpdateView(vm) => self.apply_view(&vm),
        }
    }

    fn start_timer(self: &Rc<Self>, id: TimerId, delay: Duration) {
        let weak = Rc::downgrade(self);
        let timer = slint::Timer::default();
        timer.start(slint::TimerMode::SingleShot, delay, move || {
            if let Some(s) = weak.upgrade() {
                s.dispatch(Input::TimerFired(id));
            }
        });
        self.timers.borrow_mut().insert(id, timer);
    }

    fn read_cookies(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let block = RcBlock::new(move |cookies: NonNull<NSArray<NSHTTPCookie>>| {
            // SAFETY: WebKit passes a live array for the duration of the callback.
            let list = unsafe { cookies.as_ref() };
            let converted = convert_cookies(list);
            if let Some(s) = weak.upgrade() {
                s.dispatch(Input::CookiesRead(converted));
            }
        });
        // SAFETY: a live cookie store on the main thread; the block is copied by WebKit.
        unsafe { self.data_store.httpCookieStore().getAllCookies(&block) };
    }

    fn apply_view(&self, vm: &ViewModel) {
        let c = &self.controls;
        let title = if vm.show_check {
            format!("\u{2713} {}", vm.title)
        } else {
            vm.title.clone()
        };
        c.title.setStringValue(&NSString::from_str(&title));
        c.status
            .setStringValue(&NSString::from_str(&vm.status_text));
        c.address.setStringValue(&NSString::from_str(&vm.address));
        c.reload.setTitle(&NSString::from_str(&if vm.is_loading {
            tokenmon_core::tr!("Stop")
        } else {
            tokenmon_core::tr!("Reload")
        }));
        c.finish.setTitle(&NSString::from_str(&vm.primary_title));
        c.back.setEnabled(vm.back_enabled);
        c.forward.setEnabled(vm.forward_enabled);
        c.finish.setEnabled(vm.primary_enabled);
        c.close_popup.setHidden(!vm.show_close_popup);
        c.back
            .setToolTip(Some(&NSString::from_str(&vm.back_tooltip)));
    }

    /// The window closed, by any means.
    fn on_closed(self: &Rc<Self>) {
        if self.closed_notified.replace(true) {
            return;
        }
        self.dispatch(Input::WindowClosed);
        self.delegate.on_closed();
        self.timers.borrow_mut().clear();
        for popup in self.popups.borrow_mut().drain(..) {
            // SAFETY: a live web view on the main thread.
            unsafe { popup.stopLoading() };
            popup.removeFromSuperview();
        }
        if let Some(main) = self.main.borrow_mut().take() {
            // SAFETY: a live web view on the main thread.
            unsafe { main.stopLoading() };
            main.removeFromSuperview();
        }
        super::dock::hide_if_no_windows();
        let slug = self.slug.clone();
        // The window is still delivering this callback; release it on the next turn.
        slint::Timer::single_shot(Duration::ZERO, move || {
            WINDOWS.with(|w| {
                w.borrow_mut().remove(&slug);
            });
        });
    }
}

fn convert_cookies(list: &NSArray<NSHTTPCookie>) -> Vec<WebCookie> {
    list.iter()
        .map(|c| WebCookie {
            name: c.name().to_string(),
            value: c.value().to_string(),
            domain: c.domain().to_string(),
            path: c.path().to_string(),
            http_only: c.isHTTPOnly(),
            secure: c.isSecure(),
            expires_unix: c.expiresDate().map(|d| d.timeIntervalSince1970()),
        })
        .collect()
}

/// A menu-less app has no Cut, Copy, Paste or Select All key equivalents, so
/// typing a password or pasting a code in a sign-in page would not work. Adds
/// the standard Edit menu once.
fn ensure_edit_menu(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    let main_menu = app.mainMenu().unwrap_or_else(|| {
        let m = NSMenu::new(mtm);
        app.setMainMenu(Some(&m));
        m
    });
    if main_menu
        .itemWithTitle(&NSString::from_str(&tokenmon_core::tr!("Edit")))
        .is_some()
    {
        return;
    }
    let edit = NSMenu::initWithTitle(
        NSMenu::alloc(mtm),
        &NSString::from_str(&tokenmon_core::tr!("Edit")),
    );
    for (title, action, key) in [
        (tokenmon_core::tr!("Undo"), sel!(undo:), "z"),
        (tokenmon_core::tr!("Cut"), sel!(cut:), "x"),
        (tokenmon_core::tr!("Copy"), sel!(copy:), "c"),
        (tokenmon_core::tr!("Paste"), sel!(paste:), "v"),
        (tokenmon_core::tr!("Select All"), sel!(selectAll:), "a"),
    ] {
        // SAFETY: standard responder-chain actions, handled by the first responder.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(&title),
                Some(action),
                &NSString::from_str(key),
            )
        };
        edit.addItem(&item);
    }
    // SAFETY: a plain item holding the submenu.
    let holder = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(&tokenmon_core::tr!("Edit")),
            None,
            &NSString::from_str(""),
        )
    };
    holder.setSubmenu(Some(&edit));
    main_menu.addItem(&holder);
}
