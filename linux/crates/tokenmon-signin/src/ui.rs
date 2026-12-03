//! The GTK window: chrome drawn with GTK widgets, pages in wry/WebKitGTK 4.1
//! web views with an ephemeral (private-mode) data store, so nothing the page
//! stores reaches the disk. The helper holds no sign-in logic: it reports what
//! happens and does what the parent says.
//!
//! Navigation is gated in two places. WebKit's policy callback (every frame)
//! asks the parent with `main_frame: false`, which only checks the scheme, so
//! captcha frames load. The view's own page is checked when its load starts or
//! redirects (`main_frame: true`, the host allowlist); a refused load is
//! stopped and replaced by `about:blank`.

use std::cell::{Cell, RefCell};
use std::io::{self, Write};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gtk::glib;
use gtk::prelude::*;
use tokenmon_signin::handshake::{DECISION_TIMEOUT, await_decision};
use tokenmon_signin::snapshot::SnapshotTracker;
use tokenmon_signin_protocol::{
    Button, CookieItem, ErrorCode, HelperMsg, HostMsg, Labels, Line, LoadStage, OpenParams, View,
    ViewState, decode, encode, read_line,
};
use webkit2gtk::{
    LoadEvent, NavigationPolicyDecision, NavigationPolicyDecisionExt, PolicyDecisionExt,
    PolicyDecisionType, ResponsePolicyDecision, ResponsePolicyDecisionExt, URIRequestExt,
    WebViewExt,
};
use wry::{
    NewWindowResponse, WebView as WryView, WebViewBuilder, WebViewBuilderExtUnix, WebViewExtUnix,
};

/// Messages from the stdin reader thread to the GTK thread.
#[allow(clippy::large_enum_variant)] // one short-lived message at a time
enum Event {
    Host(HostMsg),
    ParentGone,
}

/// Serialized writes to stdout (one JSON object per line).
#[derive(Clone)]
struct Out(Arc<Mutex<io::Stdout>>);

impl Out {
    fn send(&self, msg: &HelperMsg) {
        let mut line = encode(msg);
        line.push('\n');
        let mut stdout = self.0.lock().expect("stdout lock");
        if stdout
            .write_all(line.as_bytes())
            .and_then(|()| stdout.flush())
            .is_err()
        {
            // The parent is gone; nothing to report to.
            std::process::exit(0);
        }
    }

    fn fail(&self, code: ErrorCode, message: &str) -> ! {
        self.send(&HelperMsg::Error {
            code,
            message: message.to_owned(),
        });
        std::process::exit(1);
    }
}

/// Reads the parent's lines: navigation answers go to their own channel (the
/// GTK thread is blocked waiting for them), everything else to the GTK loop.
fn spawn_reader(events: mpsc::Sender<Event>, decisions: mpsc::Sender<(u64, bool)>) {
    std::thread::spawn(move || {
        let mut stdin = io::BufReader::new(io::stdin());
        loop {
            match read_line(&mut stdin) {
                Ok(Ok(Line::Text(text))) => match decode::<HostMsg>(&text) {
                    Ok(HostMsg::NavDecision { id, allow }) => {
                        let _ = decisions.send((id, allow));
                    }
                    Ok(msg) => {
                        let _ = events.send(Event::Host(msg));
                    }
                    Err(_) => {}
                },
                Ok(Err(_)) => {}
                Ok(Ok(Line::Eof)) | Err(_) => {
                    let _ = events.send(Event::ParentGone);
                    return;
                }
            }
        }
    });
}

/// Starts the helper: waits for `open`, builds the window, serves the parent.
pub fn run() {
    let out = Out(Arc::new(Mutex::new(io::stdout())));
    if gtk::init().is_err() {
        out.fail(ErrorCode::NoDisplay, "GTK could not open a display");
    }
    let (events_tx, events_rx) = mpsc::channel();
    let (decisions_tx, decisions_rx) = mpsc::channel();
    spawn_reader(events_tx, decisions_tx);

    let open = loop {
        match events_rx.recv() {
            Ok(Event::Host(HostMsg::Open(params))) => break params,
            Ok(Event::Host(_)) => {}
            Ok(Event::ParentGone) | Err(_) => return,
        }
    };
    let ui = Ui::build(out.clone(), decisions_rx, &open);
    if let Err(e) = ui.start(&open) {
        out.fail(ErrorCode::WebView, &e.to_string());
    }
    out.send(&HelperMsg::Ready);
    glib::timeout_add_local(Duration::from_millis(25), move || {
        while let Ok(event) = events_rx.try_recv() {
            ui.handle(event);
        }
        glib::ControlFlow::Continue
    });
    gtk::main();
}

struct Popup {
    id: u64,
    page: gtk::Box,
    view: WryView,
}

struct Ui {
    out: Out,
    decisions: Receiver<(u64, bool)>,
    next_request: Cell<u64>,
    labels: Labels,
    user_agent: Option<String>,
    window: gtk::Window,
    body: gtk::Stack,
    title: gtk::Label,
    status: gtk::Label,
    address: gtk::Label,
    back: gtk::Button,
    forward: gtk::Button,
    reload: gtk::Button,
    close_popup: gtk::Button,
    spinner: gtk::Spinner,
    primary: gtk::Button,
    main: RefCell<Option<(gtk::Box, WryView)>>,
    popups: RefCell<Vec<Popup>>,
    next_popup: Cell<u64>,
    snapshots: RefCell<SnapshotTracker>,
}

fn label(xalign: f32) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_xalign(xalign);
    l.set_hexpand(true);
    l
}

impl Ui {
    fn build(out: Out, decisions: Receiver<(u64, bool)>, open: &OpenParams) -> Rc<Self> {
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title(&open.title);
        window.set_default_size(
            i32::try_from(open.width).unwrap_or(920),
            i32::try_from(open.height).unwrap_or(700),
        );
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        root.set_border_width(8);

        let title = label(0.0);
        let status = label(0.0);
        root.pack_start(&title, false, false, 0);
        root.pack_start(&status, false, false, 0);

        let nav = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let back = gtk::Button::with_label("\u{2190}");
        let forward = gtk::Button::with_label("\u{2192}");
        let reload = gtk::Button::with_label("\u{27f3}");
        let address = label(0.0);
        let close_popup = gtk::Button::with_label(&open.labels.close_popup);
        for w in [&back, &forward, &reload] {
            nav.pack_start(w, false, false, 0);
        }
        nav.pack_start(&address, true, true, 0);
        nav.pack_end(&close_popup, false, false, 0);
        root.pack_start(&nav, false, false, 0);

        let body = gtk::Stack::new();
        root.pack_start(&body, true, true, 0);

        let footer = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let spinner = gtk::Spinner::new();
        let cancel = gtk::Button::with_label(&open.labels.cancel);
        let primary = gtk::Button::with_label("");
        footer.pack_start(&spinner, false, false, 0);
        footer.pack_end(&primary, false, false, 0);
        footer.pack_end(&cancel, false, false, 0);
        root.pack_start(&footer, false, false, 0);
        window.add(&root);

        back.set_tooltip_text(Some(&open.labels.back));
        forward.set_tooltip_text(Some(&open.labels.forward));
        reload.set_tooltip_text(Some(&open.labels.reload));
        for button in [&back, &forward, &reload] {
            button.set_sensitive(false);
        }
        // Hidden until the parent's view model shows them.
        close_popup.set_no_show_all(true);
        spinner.set_no_show_all(true);

        let ui = Rc::new(Self {
            out,
            decisions,
            next_request: Cell::new(1),
            labels: open.labels.clone(),
            user_agent: open.user_agent.clone(),
            window,
            body,
            title,
            status,
            address,
            back,
            forward,
            reload,
            close_popup,
            spinner,
            primary,
            main: RefCell::new(None),
            popups: RefCell::new(Vec::new()),
            next_popup: Cell::new(1),
            snapshots: RefCell::new(SnapshotTracker::default()),
        });
        ui.connect_chrome(&cancel);
        ui
    }

    fn click(&self, button: Button) {
        self.out.send(&HelperMsg::Click { button });
    }

    fn connect_chrome(self: &Rc<Self>, cancel: &gtk::Button) {
        let ui = Rc::clone(self);
        self.back.connect_clicked(move |_| ui.click(Button::Back));
        let ui = Rc::clone(self);
        self.close_popup
            .connect_clicked(move |_| ui.click(Button::ClosePopup));
        let ui = Rc::clone(self);
        self.primary
            .connect_clicked(move |_| ui.click(Button::Finish));
        let ui = Rc::clone(self);
        cancel.connect_clicked(move |_| ui.click(Button::Cancel));
        let ui = Rc::clone(self);
        self.forward.connect_clicked(move |_| {
            if let Some(view) = ui.active() {
                view.go_forward();
            }
        });
        let ui = Rc::clone(self);
        self.reload.connect_clicked(move |_| {
            if let Some(view) = ui.active() {
                if view.is_loading() {
                    view.stop_loading();
                } else {
                    view.reload();
                }
            }
        });
        // The window's close button and Escape cancel; the parent decides.
        let ui = Rc::clone(self);
        self.window.connect_delete_event(move |_, _| {
            ui.click(Button::Cancel);
            glib::Propagation::Stop
        });
        let ui = Rc::clone(self);
        self.window.connect_key_press_event(move |_, key| {
            if key.keyval() == gtk::gdk::keys::constants::Escape {
                ui.click(Button::Cancel);
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }

    /// Builds the main view, shows the window and loads the start URL.
    fn start(self: &Rc<Self>, open: &OpenParams) -> Result<(), wry::Error> {
        let (page, view) = self.make_view(View::Main, "main", None)?;
        self.body.set_visible_child(&page);
        let main = view.webview();
        *self.main.borrow_mut() = Some((page, view));
        self.window.show_all();
        main.load_uri(&open.url);
        Ok(())
    }

    /// The top popup's view, else the main view.
    fn active(&self) -> Option<webkit2gtk::WebView> {
        if let Some(p) = self.popups.borrow().last() {
            return Some(p.view.webview());
        }
        self.main.borrow().as_ref().map(|(_, v)| v.webview())
    }

    /// One page in the body stack: an ephemeral web view with the guards wired.
    fn make_view(
        self: &Rc<Self>,
        kind: View,
        name: &str,
        related: Option<webkit2gtk::WebView>,
    ) -> Result<(gtk::Box, WryView), wry::Error> {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        self.body.add_named(&page, name);
        let ui = Rc::clone(self);
        let mut builder = WebViewBuilder::new()
            .with_incognito(true)
            .with_devtools(false)
            .with_new_window_req_handler(move |url, features| {
                ui.on_new_window(&url, features.opener.webview)
            });
        if let Some(ua) = &self.user_agent {
            builder = builder.with_user_agent(ua.clone());
        }
        if let Some(related) = related {
            builder = builder.with_related_view(related);
        }
        let view = builder.build_gtk(&page)?;
        self.wire(kind, &view.webview());
        page.show_all();
        Ok((page, view))
    }

    fn wire(self: &Rc<Self>, kind: View, wv: &webkit2gtk::WebView) {
        let ui = Rc::clone(self);
        wv.connect_decide_policy(move |_, decision, ty| ui.on_policy(decision, ty));
        let ui = Rc::clone(self);
        wv.connect_load_changed(move |w, event| ui.on_load(kind, w, event));
        let ui = Rc::clone(self);
        wv.connect_uri_notify(move |_| ui.publish_snapshot());
        // No context menu: nothing of the page reaches app internals.
        wv.connect_context_menu(|_, _, _, _| true);
    }

    /// Asks the parent whether a navigation may proceed; refuses when it does
    /// not answer in time.
    fn ask(&self, url: &str, main_frame: bool) -> bool {
        let id = self.next_request.get();
        self.next_request.set(id + 1);
        self.out.send(&HelperMsg::NavRequest {
            id,
            url: url.to_owned(),
            main_frame,
        });
        await_decision(&self.decisions, id, DECISION_TIMEOUT)
    }

    fn on_policy(&self, decision: &webkit2gtk::PolicyDecision, ty: PolicyDecisionType) -> bool {
        match ty {
            PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction => {
                let Some(nav) = decision.dynamic_cast_ref::<NavigationPolicyDecision>() else {
                    return false;
                };
                let Some(uri) = nav
                    .navigation_action()
                    .and_then(|action| action.request())
                    .and_then(|request| request.uri())
                else {
                    return false;
                };
                // Any frame: the parent applies the scheme rule only.
                if self.ask(uri.as_str(), false) {
                    decision.use_();
                } else {
                    decision.ignore();
                }
                true
            }
            PolicyDecisionType::Response => {
                // Never turn a response into a download (nothing on disk).
                let Some(response) = decision.dynamic_cast_ref::<ResponsePolicyDecision>() else {
                    return false;
                };
                if response.is_mime_type_supported() {
                    false
                } else {
                    decision.ignore();
                    true
                }
            }
            _ => false,
        }
    }

    fn on_load(&self, kind: View, wv: &webkit2gtk::WebView, event: LoadEvent) {
        let url = wv.uri().map(|u| u.to_string()).unwrap_or_default();
        match event {
            LoadEvent::Started | LoadEvent::Redirected => {
                // The view's own page: the host allowlist applies.
                if !url.is_empty() && !self.ask(&url, true) {
                    wv.stop_loading();
                    wv.load_uri("about:blank");
                }
            }
            LoadEvent::Committed => self.out.send(&HelperMsg::Navigated {
                view: kind,
                url,
                stage: LoadStage::Committed,
            }),
            LoadEvent::Finished => self.out.send(&HelperMsg::Navigated {
                view: kind,
                url,
                stage: LoadStage::Finished,
            }),
            _ => {}
        }
        self.publish_snapshot();
    }

    fn publish_snapshot(&self) {
        let Some(wv) = self.active() else { return };
        let msg = self.snapshots.borrow_mut().update(
            wv.can_go_back(),
            wv.can_go_forward(),
            wv.is_loading(),
            wv.uri().map(|u| u.to_string()),
        );
        if let Some(msg) = msg {
            self.out.send(&msg);
        }
    }

    // --- popups ----------------------------------------------------------

    fn on_new_window(self: &Rc<Self>, url: &str, opener: webkit2gtk::WebView) -> NewWindowResponse {
        if !self.ask(url, true) {
            return NewWindowResponse::Deny;
        }
        let id = self.next_popup.get();
        self.next_popup.set(id + 1);
        let Ok((page, view)) = self.make_view(View::Popup, &format!("popup{id}"), Some(opener))
        else {
            return NewWindowResponse::Deny;
        };
        let widget = view.webview();
        // `window.close()` in the popup destroys the widget.
        let ui = Rc::clone(self);
        widget.connect_destroy(move |_| ui.popup_gone(id));
        self.body.set_visible_child(&page);
        self.popups.borrow_mut().push(Popup { id, page, view });
        self.out.send(&HelperMsg::PopupOpened);
        self.snapshots.borrow_mut().reset();
        self.publish_snapshot();
        NewWindowResponse::Create { webview: widget }
    }

    fn close_top_popup(&self) {
        let id = self.popups.borrow().last().map(|p| p.id);
        if let Some(id) = id {
            self.popup_gone(id);
        }
    }

    /// Removes a popup (user closed it, or the page did) and tells the parent.
    fn popup_gone(&self, id: u64) {
        let removed = {
            let mut popups = self.popups.borrow_mut();
            let Some(pos) = popups.iter().position(|p| p.id == id) else {
                return;
            };
            popups.remove(pos)
        };
        let below = self
            .popups
            .borrow()
            .last()
            .map(|p| p.page.clone())
            .or_else(|| self.main.borrow().as_ref().map(|(page, _)| page.clone()));
        if let Some(page) = below {
            self.body.set_visible_child(&page);
        }
        self.body.remove(&removed.page);
        // Dropping the web view inside its own destroy signal is unsafe
        // territory for the engine: do it from the main loop, later.
        glib::idle_add_local_once(move || drop(removed.view));
        self.out.send(&HelperMsg::PopupClosed);
        self.snapshots.borrow_mut().reset();
        self.publish_snapshot();
    }

    // --- parent messages ---------------------------------------------------

    fn handle(&self, event: Event) {
        let Event::Host(msg) = event else {
            // Parent gone: leave without announcing.
            gtk::main_quit();
            return;
        };
        match msg {
            HostMsg::Open(_) | HostMsg::NavDecision { .. } => {}
            HostMsg::View(state) => self.apply_view(&state),
            HostMsg::Back => {
                if let Some(view) = self.active() {
                    view.go_back();
                }
            }
            HostMsg::ClosePopup => self.close_top_popup(),
            HostMsg::Blank => {
                if let Some(view) = self.active() {
                    view.load_uri("about:blank");
                }
            }
            HostMsg::ReadCookies => self.read_cookies(),
            HostMsg::Focus => self.window.present(),
            HostMsg::Close => {
                self.out.send(&HelperMsg::Closed);
                gtk::main_quit();
            }
        }
    }

    fn apply_view(&self, v: &ViewState) {
        let check = if v.show_check { "\u{2713} " } else { "" };
        self.title.set_text(&format!("{check}{}", v.title));
        self.status.set_text(&v.status_text);
        self.back.set_sensitive(v.back_enabled);
        self.back.set_tooltip_text(Some(&v.back_tooltip));
        self.forward.set_sensitive(v.forward_enabled);
        self.reload.set_sensitive(true);
        self.reload
            .set_label(if v.is_loading { "\u{2715}" } else { "\u{27f3}" });
        self.reload.set_tooltip_text(Some(if v.is_loading {
            &self.labels.stop
        } else {
            &self.labels.reload
        }));
        self.address.set_text(&v.address);
        self.address.set_tooltip_text(Some(&v.full_url));
        self.close_popup.set_visible(v.show_close_popup);
        self.spinner.set_visible(v.finishing_spinner);
        if v.finishing_spinner {
            self.spinner.start();
        } else {
            self.spinner.stop();
        }
        self.primary.set_label(&v.primary_title);
        self.primary.set_sensitive(v.primary_enabled);
    }

    /// Every cookie of the ephemeral session, `HttpOnly` ones included. The
    /// values go to the parent only; they are never logged here.
    fn read_cookies(&self) {
        let items = match self.main.borrow().as_ref().map(|(_, v)| v.cookies()) {
            Some(Ok(cookies)) => cookies
                .iter()
                .map(|c| CookieItem {
                    name: c.name().to_owned(),
                    value: c.value().to_owned(),
                    domain: c.domain().unwrap_or_default().to_owned(),
                    path: c.path().unwrap_or("/").to_owned(),
                    secure: c.secure().unwrap_or(false),
                    http_only: c.http_only().unwrap_or(false),
                    expires_unix: c.expires_datetime().map(|t| t.unix_timestamp() as f64),
                })
                .collect(),
            _ => Vec::new(),
        };
        self.out.send(&HelperMsg::Cookies { items });
    }
}
