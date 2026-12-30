//! One sign-in window: the shared [`SignInMachine`] with its navigation rules.
//! Swift reports what the web view did and performs the effects it gets back.
//! The captured cookies are adopted here, so Swift never handles the session.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokenmon_core::{CapturedSession, CookieAuthSession, ProviderAuthSession};
use tokenmon_platform::secrets::SecretStoreError;
use tokenmon_platform::webauth::gate::NavigationPolicy;
use tokenmon_platform::webauth::nav::NavSnapshot;
use tokenmon_platform::webauth::{
    Action, CapturedCookies, Input, SignInConfig, SignInMachine, TimerId, ViewKind, ViewModel,
    WebCookie,
};

/// A cookie of the sign-in window's data store. It is a credential.
#[derive(Clone, uniffi::Record)]
pub struct Cookie {
    /// Name.
    pub name: String,
    /// Value (secret).
    pub value: String,
    /// Domain attribute.
    pub domain: String,
    /// Path attribute.
    pub path: String,
    /// `HttpOnly` flag.
    pub http_only: bool,
    /// `Secure` flag.
    pub secure: bool,
    /// Expiry as Unix seconds; `None` for a session cookie.
    pub expires_unix: Option<f64>,
}

impl From<Cookie> for WebCookie {
    fn from(c: Cookie) -> Self {
        Self {
            name: c.name,
            value: c.value,
            domain: c.domain,
            path: c.path,
            http_only: c.http_only,
            secure: c.secure,
            expires_unix: c.expires_unix,
        }
    }
}

/// The one-shot timers the machine asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SignInTimer {
    /// The "choose Finish" hint.
    StatusHint,
    /// Waiting for popups to close.
    PopupPoll,
    /// The provider's return delay.
    ReturnDelay,
    /// Between cookie reads.
    CaptureAttempt,
    /// Before the automatic retry.
    AutoRetry,
    /// Before closing after success.
    ConfirmDismiss,
}

impl From<TimerId> for SignInTimer {
    fn from(id: TimerId) -> Self {
        match id {
            TimerId::StatusHint => Self::StatusHint,
            TimerId::PopupPoll => Self::PopupPoll,
            TimerId::ReturnDelay => Self::ReturnDelay,
            TimerId::CaptureAttempt => Self::CaptureAttempt,
            TimerId::AutoRetry => Self::AutoRetry,
            TimerId::ConfirmDismiss => Self::ConfirmDismiss,
        }
    }
}

impl From<SignInTimer> for TimerId {
    fn from(timer: SignInTimer) -> Self {
        match timer {
            SignInTimer::StatusHint => Self::StatusHint,
            SignInTimer::PopupPoll => Self::PopupPoll,
            SignInTimer::ReturnDelay => Self::ReturnDelay,
            SignInTimer::CaptureAttempt => Self::CaptureAttempt,
            SignInTimer::AutoRetry => Self::AutoRetry,
            SignInTimer::ConfirmDismiss => Self::ConfirmDismiss,
        }
    }
}

/// What the web view or its chrome did.
#[derive(Clone, uniffi::Enum)]
pub enum SignInEvent {
    /// The sheet is on screen.
    Opened,
    /// A page finished loading.
    Loaded {
        /// In a popup rather than the main view.
        popup: bool,
        /// Final URL.
        url: String,
    },
    /// The active view's history or loading state changed.
    Navigation {
        /// It has history to go back to.
        can_go_back: bool,
        /// A load is in flight.
        is_loading: bool,
        /// Current URL.
        url: Option<String>,
    },
    /// A popup was shown.
    PopupOpened,
    /// A popup was dismissed.
    PopupClosed,
    /// Back.
    BackTapped,
    /// Close the popup.
    ClosePopupTapped,
    /// Finish or try again.
    FinishTapped,
    /// Cancel.
    CancelTapped,
    /// The sheet was closed by any means.
    Closed,
    /// A timer fired.
    TimerFired {
        /// Which.
        timer: SignInTimer,
    },
    /// The answer to [`SignInEffect::ReadCookies`].
    CookiesRead {
        /// Every cookie of the window's data store.
        cookies: Vec<Cookie>,
    },
}

impl From<SignInEvent> for Input {
    fn from(event: SignInEvent) -> Self {
        match event {
            SignInEvent::Opened => Self::Opened,
            SignInEvent::Loaded { popup, url } => Self::NavigationFinished {
                view: if popup {
                    ViewKind::Popup
                } else {
                    ViewKind::Main
                },
                url,
            },
            SignInEvent::Navigation {
                can_go_back,
                is_loading,
                url,
            } => Self::NavSnapshot(NavSnapshot {
                can_go_back,
                can_go_forward: false,
                is_loading,
                current_url: url,
            }),
            SignInEvent::PopupOpened => Self::PopupOpened,
            SignInEvent::PopupClosed => Self::PopupClosed,
            SignInEvent::BackTapped => Self::BackClicked,
            SignInEvent::ClosePopupTapped => Self::ClosePopupClicked,
            SignInEvent::FinishTapped => Self::FinishClicked,
            SignInEvent::CancelTapped => Self::CancelClicked,
            SignInEvent::Closed => Self::WindowClosed,
            SignInEvent::TimerFired { timer } => Self::TimerFired(timer.into()),
            SignInEvent::CookiesRead { cookies } => {
                Self::CookiesRead(cookies.into_iter().map(WebCookie::from).collect())
            }
        }
    }
}

/// What the sheet's chrome displays.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
#[allow(clippy::struct_excessive_bools)] // one flag per control state
pub struct SignInView {
    /// Header status.
    pub status: String,
    /// Back is enabled.
    pub back_enabled: bool,
    /// A popup is showing.
    pub has_popup: bool,
    /// The session is being captured.
    pub finishing: bool,
    /// Signed in.
    pub done: bool,
    /// Finish button title.
    pub primary_title: String,
    /// Finish button enabled.
    pub primary_enabled: bool,
    /// A warning about the page on screen.
    pub notice: Option<String>,
}

/// Google refuses to sign in inside an embedded web view, and the app presents
/// itself as what it is, so the user is pointed at another way in.
fn notice_for(url: &str) -> Option<String> {
    url.starts_with("https://accounts.google.com/").then(|| {
        "Google may refuse this window. If it does, go back and sign in with your email.".to_owned()
    })
}

impl From<ViewModel> for SignInView {
    fn from(vm: ViewModel) -> Self {
        Self {
            status: vm.status_text,
            back_enabled: vm.back_enabled,
            has_popup: vm.show_close_popup,
            finishing: vm.finishing_spinner,
            done: vm.show_check,
            primary_title: vm.primary_title,
            primary_enabled: vm.primary_enabled,
            notice: notice_for(&vm.full_url),
        }
    }
}

/// What Swift has to do next, in order.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SignInEffect {
    /// (Re)start a one-shot timer.
    StartTimer {
        /// Which.
        timer: SignInTimer,
        /// Delay in milliseconds.
        millis: u64,
    },
    /// Stop a timer.
    CancelTimer {
        /// Which.
        timer: SignInTimer,
    },
    /// Go back in the active view.
    GoBack,
    /// Dismiss the top popup, then report [`SignInEvent::PopupClosed`].
    ClosePopup,
    /// Report [`SignInEvent::CookiesRead`].
    ReadCookies,
    /// Close the sheet.
    Close,
    /// Redraw the chrome.
    Show {
        /// New contents.
        view: SignInView,
    },
    /// The session is stored: refresh the usage.
    Completed,
}

/// Whether a page may load, and what follows when it may not.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct NavigationDecision {
    /// Load it.
    pub allowed: bool,
    /// Effects of the refusal.
    pub effects: Vec<SignInEffect>,
}

/// One sign-in window.
#[derive(uniffi::Object)]
pub struct SignIn {
    title: String,
    start_url: String,
    navigation: NavigationPolicy,
    machine: Mutex<SignInMachine>,
    session: Arc<CookieAuthSession>,
    /// Runs once the session is stored.
    signed_in: Box<dyn Fn() + Send + Sync>,
}

impl SignIn {
    pub(crate) fn new(
        config: &SignInConfig,
        session: Arc<CookieAuthSession>,
        signed_in: Box<dyn Fn() + Send + Sync>,
    ) -> Arc<Self> {
        Arc::new(Self {
            title: config.title.clone(),
            start_url: config.start_url.clone(),
            navigation: NavigationPolicy::from_config(config),
            machine: Mutex::new(SignInMachine::new(config)),
            session,
            signed_in,
        })
    }

    fn machine(&self) -> MutexGuard<'_, SignInMachine> {
        self.machine.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stores a capture; the error is what the user is shown.
    fn adopt(&self, captured: CapturedCookies) -> Result<Option<String>, String> {
        let email = captured.email.clone();
        self.session
            .adopt(&CapturedSession {
                cookie_header: captured.cookie_header,
                email: captured.email,
            })
            .map_err(|e| SecretStoreError::classify(&e).to_string())?;
        Ok(email)
    }

    fn drive(&self, input: Input) -> Vec<SignInEffect> {
        let mut inputs = VecDeque::from([input]);
        let mut effects = Vec::new();
        while let Some(input) = inputs.pop_front() {
            // The lock is released before the Keychain is called.
            let actions = self.machine().handle(input);
            for action in actions {
                effects.push(match action {
                    Action::Adopt(captured) => {
                        inputs.push_back(Input::AdoptFinished(self.adopt(captured)));
                        continue;
                    }
                    // Only OpenCode reads the return page's address.
                    Action::OnReturned(_) => continue,
                    Action::StartTimer { id, delay } => SignInEffect::StartTimer {
                        timer: id.into(),
                        millis: u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                    },
                    Action::CancelTimer(id) => SignInEffect::CancelTimer { timer: id.into() },
                    Action::GoBack => SignInEffect::GoBack,
                    Action::ClosePopup => SignInEffect::ClosePopup,
                    Action::ReadCookies => SignInEffect::ReadCookies,
                    Action::CloseWindow => SignInEffect::Close,
                    Action::NotifyComplete => {
                        (self.signed_in)();
                        SignInEffect::Completed
                    }
                    Action::UpdateView(vm) => SignInEffect::Show { view: vm.into() },
                });
            }
        }
        effects
    }
}

#[uniffi::export]
impl SignIn {
    /// The sheet's title.
    pub fn title(&self) -> String {
        self.title.clone()
    }

    /// The first page to load.
    pub fn start_url(&self) -> String {
        self.start_url.clone()
    }

    /// The chrome as it is now.
    pub fn view(&self) -> SignInView {
        self.machine().view_model().into()
    }

    /// Whether the main view, a popup or a frame inside a page may load `url`.
    /// `is_main_frame` is true for the view's own page and for a popup.
    pub fn decide(&self, url: &str, is_main_frame: bool) -> NavigationDecision {
        let allowed = self.navigation.allows_frame(url, is_main_frame);
        let refused = (!allowed && is_main_frame)
            .then(|| self.navigation.refused_host(url))
            .flatten();
        NavigationDecision {
            allowed,
            effects: refused.map_or_else(Vec::new, |host| {
                self.drive(Input::NavigationRefused { host })
            }),
        }
    }

    /// Advances the sign-in by one event.
    pub fn handle(&self, event: SignInEvent) -> Vec<SignInEffect> {
        self.drive(event.into())
    }
}
