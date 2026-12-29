//! One sign-in session: the portable [`SignInMachine`] driven over a helper
//! link. Mirrors what the WebView2 and WebKit hosts do: events from the
//! browser become [`Input`]s, the machine's [`Action`]s are executed, and the
//! host contains no sign-in decisions of its own.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use tokenmon_platform::webauth::gate::NavigationPolicy;
use tokenmon_platform::webauth::machine::{
    Action, Input, SignInMachine, TimerId, ViewKind, ViewModel,
};
use tokenmon_platform::webauth::nav::NavSnapshot;
use tokenmon_platform::webauth::{SignInConfig, SignInDelegate, WebCookie};
use tokenmon_signin_protocol::{
    Button, CookieItem, HelperMsg, HostMsg, LoadStage, View, ViewState,
};

use super::link::{HelperLink, Recv};

/// Longest a link wait lasts, so controls and the deadline are checked often.
const POLL: Duration = Duration::from_millis(50);

/// Requests from the host to a running session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// Raise the window (a second `open` for the same provider).
    Focus,
    /// Close the window: scoped sign-out of a session that is still open.
    SignOut,
}

/// Timing knobs of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionTimeouts {
    /// Longest wait for the helper's `ready` after `open`.
    pub startup: Duration,
    /// Longest a window may stay open; it is then closed as if cancelled.
    pub lifetime: Duration,
    /// How long a closing helper may take to confirm before it is killed.
    pub close_grace: Duration,
}

impl Default for SessionTimeouts {
    fn default() -> Self {
        Self {
            startup: Duration::from_secs(20),
            lifetime: Duration::from_mins(30),
            close_grace: Duration::from_millis(1500),
        }
    }
}

/// The chrome state the helper draws, from the machine's view model.
pub fn view_state(vm: &ViewModel) -> ViewState {
    ViewState {
        title: vm.title.clone(),
        status_text: vm.status_text.clone(),
        show_check: vm.show_check,
        back_enabled: vm.back_enabled,
        back_tooltip: vm.back_tooltip.clone(),
        forward_enabled: vm.forward_enabled,
        is_loading: vm.is_loading,
        address: vm.address.clone(),
        full_url: vm.full_url.clone(),
        show_close_popup: vm.show_close_popup,
        finishing_spinner: vm.finishing_spinner,
        primary_title: vm.primary_title.clone(),
        primary_enabled: vm.primary_enabled,
    }
}

/// Moves the cookies out of the wire items (which wipe what is left) into
/// the capture type.
pub fn web_cookies(mut items: Vec<CookieItem>) -> Vec<WebCookie> {
    items
        .iter_mut()
        .map(|item| WebCookie {
            name: std::mem::take(&mut item.name),
            value: std::mem::take(&mut item.value),
            domain: std::mem::take(&mut item.domain),
            path: std::mem::take(&mut item.path),
            http_only: item.http_only,
            secure: item.secure,
            expires_unix: item.expires_unix,
        })
        .collect()
}

/// A running session. Build it with the link that already answered `ready`,
/// then [`run`](Self::run) it on its own thread.
pub struct Session {
    machine: SignInMachine,
    policy: NavigationPolicy,
    delegate: Arc<dyn SignInDelegate>,
    link: Box<dyn HelperLink>,
    controls: Receiver<Control>,
    timers: HashMap<TimerId, Instant>,
    timeouts: SessionTimeouts,
    closed: bool,
}

impl Session {
    /// A session over `link`.
    pub fn new(
        config: &SignInConfig,
        delegate: Arc<dyn SignInDelegate>,
        link: Box<dyn HelperLink>,
        controls: Receiver<Control>,
        timeouts: SessionTimeouts,
    ) -> Self {
        Self {
            machine: SignInMachine::new(config),
            policy: NavigationPolicy::from_config(config),
            delegate,
            link,
            controls,
            timers: HashMap::new(),
            timeouts,
            closed: false,
        }
    }

    /// Runs until the window is closed (any reason), then kills the helper.
    pub fn run(mut self) {
        let deadline = Instant::now() + self.timeouts.lifetime;
        self.dispatch(Input::Opened);
        while !self.closed {
            self.drain_controls();
            if self.closed {
                break;
            }
            if Instant::now() >= deadline {
                tracing::warn!("sign-in window timed out; closing it");
                self.dispatch(Input::CancelClicked);
                continue;
            }
            match self.link.recv(self.next_wait()) {
                Recv::Msg(msg) => self.on_helper(msg),
                Recv::Timeout => {}
                Recv::Closed => {
                    tracing::warn!("the sign-in helper went away");
                    self.window_gone();
                }
            }
            self.fire_due_timers();
        }
        self.link.kill();
    }

    fn next_wait(&self) -> Duration {
        let now = Instant::now();
        self.timers
            .values()
            .map(|due| due.saturating_duration_since(now))
            .min()
            .map_or(POLL, |d| d.min(POLL))
    }

    fn drain_controls(&mut self) {
        loop {
            match self.controls.try_recv() {
                Ok(Control::Focus) => self.send(&HostMsg::Focus),
                Ok(Control::SignOut) => self.dispatch(Input::CancelClicked),
                Err(TryRecvError::Empty) => return,
                // The host dropped its side: nobody can reach us any more.
                Err(TryRecvError::Disconnected) => {
                    self.dispatch(Input::CancelClicked);
                    return;
                }
            }
        }
    }

    fn fire_due_timers(&mut self) {
        let now = Instant::now();
        let mut due: Vec<(Instant, TimerId)> = self
            .timers
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(id, at)| (*at, *id))
            .collect();
        due.sort_by_key(|(at, _)| *at);
        for (_, id) in due {
            // A timer fired earlier in this pass may have cancelled it.
            if self.timers.remove(&id).is_some() {
                self.dispatch(Input::TimerFired(id));
            }
        }
    }

    fn send(&mut self, msg: &HostMsg) {
        if self.link.send(msg).is_err() {
            // The reader side reports the loss; just stop talking.
            tracing::debug!("the sign-in helper is not accepting messages");
        }
    }

    fn on_helper(&mut self, msg: HelperMsg) {
        match msg {
            HelperMsg::Ready => {}
            HelperMsg::NavRequest {
                id,
                url,
                main_frame,
            } => {
                let allow = self.policy.allows_frame(&url, main_frame);
                self.send(&HostMsg::NavDecision { id, allow });
                if main_frame && !allow {
                    self.report_refused(&url);
                }
            }
            HelperMsg::Navigated { view, url, stage } => self.on_navigated(view, &url, stage),
            HelperMsg::Snapshot {
                can_go_back,
                can_go_forward,
                loading,
                url,
            } => self.dispatch(Input::NavSnapshot(NavSnapshot {
                can_go_back,
                can_go_forward,
                is_loading: loading,
                current_url: url,
            })),
            HelperMsg::PopupOpened => self.dispatch(Input::PopupOpened),
            HelperMsg::PopupClosed => self.dispatch(Input::PopupClosed),
            HelperMsg::Click { button } => self.dispatch(match button {
                Button::Back => Input::BackClicked,
                Button::ClosePopup => Input::ClosePopupClicked,
                Button::Finish => Input::FinishClicked,
                Button::Cancel => Input::CancelClicked,
            }),
            HelperMsg::Cookies { items } => self.dispatch(Input::CookiesRead(web_cookies(items))),
            HelperMsg::Closed => self.window_gone(),
            HelperMsg::Error { code, message } => {
                tracing::warn!("the sign-in helper reported {code:?}: {message}");
                self.window_gone();
            }
        }
    }

    fn report_refused(&mut self, url: &str) {
        if let Some(host) = self.policy.refused_host(url) {
            self.dispatch(Input::NavigationRefused { host });
        }
    }

    /// A page that committed on a host the allowlist refuses (a main-frame
    /// navigation the engine could not tell from an embedded frame) is blanked
    /// and never reaches the machine.
    fn on_navigated(&mut self, view: View, url: &str, stage: LoadStage) {
        if !self.policy.allows(url) {
            tracing::warn!("blanking a page on a refused host");
            self.send(&HostMsg::Blank);
            self.report_refused(url);
            return;
        }
        if stage == LoadStage::Finished {
            let view = match view {
                View::Main => ViewKind::Main,
                View::Popup => ViewKind::Popup,
            };
            self.dispatch(Input::NavigationFinished {
                view,
                url: url.to_owned(),
            });
        }
    }

    /// The window is gone without us asking (helper crash, window manager).
    fn window_gone(&mut self) {
        if self.closed {
            return;
        }
        self.closed = true;
        // Nothing may be left running when the app hears the window is gone.
        self.link.kill();
        self.delegate.on_closed();
        self.dispatch_closed();
    }

    fn dispatch_closed(&mut self) {
        // The machine is told once, with the window already marked closed.
        for action in self.machine.handle(Input::WindowClosed) {
            if let Action::CancelTimer(id) = action {
                self.timers.remove(&id);
            }
        }
    }

    fn dispatch(&mut self, input: Input) {
        let mut queue = VecDeque::from([input]);
        while let Some(next) = queue.pop_front() {
            for action in self.machine.handle(next) {
                self.execute(action, &mut queue);
            }
        }
    }

    fn execute(&mut self, action: Action, queue: &mut VecDeque<Input>) {
        match action {
            Action::StartTimer { id, delay } => {
                self.timers.insert(id, Instant::now() + delay);
            }
            Action::CancelTimer(id) => {
                self.timers.remove(&id);
            }
            Action::GoBack => self.send(&HostMsg::Back),
            Action::ClosePopup => self.send(&HostMsg::ClosePopup),
            Action::ReadCookies => self.send(&HostMsg::ReadCookies),
            Action::Adopt(captured) => {
                queue.push_back(Input::AdoptFinished(self.delegate.adopt(captured)));
            }
            Action::OnReturned(url) => self.delegate.on_returned(&url),
            Action::NotifyComplete => self.delegate.on_complete(),
            Action::CloseWindow => self.close_window(queue),
            Action::UpdateView(vm) => self.send(&HostMsg::View(view_state(&vm))),
        }
    }

    /// Asks the helper to close, waits briefly for it to confirm, then kills
    /// it either way: the ephemeral store dies with the process.
    fn close_window(&mut self, queue: &mut VecDeque<Input>) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.send(&HostMsg::Close);
        let give_up = Instant::now() + self.timeouts.close_grace;
        while Instant::now() < give_up {
            match self.link.recv(POLL) {
                Recv::Msg(HelperMsg::Closed | HelperMsg::Error { .. }) | Recv::Closed => break,
                Recv::Msg(_) | Recv::Timeout => {}
            }
        }
        self.link.kill();
        self.delegate.on_closed();
        queue.push_back(Input::WindowClosed);
    }
}
