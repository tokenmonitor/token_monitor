//! [`LinuxWebAuthHost`]: the `WebAuthHost` of the Linux client.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use tokenmon_platform::webauth::config::WINDOW_SIZE;
use tokenmon_platform::webauth::gate::NavigationPolicy;
use tokenmon_platform::webauth::{SignInConfig, SignInDelegate, WebAuthError, WebAuthHost};
use tokenmon_signin_protocol::{ErrorCode, HelperMsg, HostMsg, Labels, OpenParams};

use super::error::{SignInHelperError, classify_startup_failure};
use super::link::{HelperLauncher, HelperLink, ProcessLauncher, Recv};
use super::session::{Control, Session, SessionTimeouts};

/// Tunables of the host.
#[derive(Debug, Clone, Copy, Default)]
pub struct HostOptions {
    /// Session timing.
    pub timeouts: SessionTimeouts,
}

struct Handle {
    controls: Sender<Control>,
    done: Arc<AtomicBool>,
}

impl Handle {
    fn live(&self) -> bool {
        !self.done.load(Ordering::SeqCst)
    }
}

/// Opens provider sign-in windows through the sign-in helper (the WebKitGTK
/// 4.1 build, else the 4.0 build when 4.1 is not installed).
///
/// One window per provider; a second `open` raises the existing one. Dropping
/// the host closes its windows (the app keeps one host for its whole life).
pub struct LinuxWebAuthHost {
    launcher: Arc<dyn HelperLauncher>,
    options: HostOptions,
    sessions: Mutex<HashMap<String, Handle>>,
}

impl LinuxWebAuthHost {
    /// A host that spawns the real helper (override variable, next to the
    /// executable, then `PATH`).
    pub fn new() -> Self {
        Self::with_launcher(Arc::new(ProcessLauncher::default()), HostOptions::default())
    }

    /// A host over any launcher (tests pass a fake).
    pub fn with_launcher(launcher: Arc<dyn HelperLauncher>, options: HostOptions) -> Self {
        Self {
            launcher,
            options,
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Whether a window of `provider_slug` is open.
    pub fn is_open(&self, provider_slug: &str) -> bool {
        self.sessions
            .lock()
            .expect("sessions lock")
            .get(provider_slug)
            .is_some_and(Handle::live)
    }
}

impl Default for LinuxWebAuthHost {
    fn default() -> Self {
        Self::new()
    }
}

fn labels() -> Labels {
    Labels {
        back: tokenmon_core::tr!("Back"),
        forward: tokenmon_core::tr!("Forward"),
        reload: tokenmon_core::tr!("Reload"),
        stop: tokenmon_core::tr!("Stop"),
        cancel: tokenmon_core::tr!("Cancel"),
        close_popup: tokenmon_core::tr!("Close popup"),
    }
}

/// Sends `open` and waits for `ready`.
fn start(
    link: &mut dyn HelperLink,
    config: &SignInConfig,
    options: &HostOptions,
) -> Result<(), SignInHelperError> {
    let open = HostMsg::Open(OpenParams {
        url: config.start_url.clone(),
        title: config.title.clone(),
        width: WINDOW_SIZE.0,
        height: WINDOW_SIZE.1,
        user_agent: None,
        labels: labels(),
    });
    if link.send(&open).is_err() {
        return Err(link.startup_failure());
    }
    let give_up = Instant::now() + options.timeouts.startup;
    loop {
        let left = give_up.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(SignInHelperError::StartTimeout);
        }
        match link.recv(left) {
            Recv::Msg(HelperMsg::Ready) => return Ok(()),
            Recv::Msg(HelperMsg::Error { code, message }) => {
                return Err(match code {
                    ErrorCode::NoDisplay => SignInHelperError::NoDisplay,
                    ErrorCode::WebView | ErrorCode::Other => {
                        classify_startup_failure(None, &message)
                    }
                });
            }
            Recv::Msg(_) => {}
            Recv::Timeout => return Err(SignInHelperError::StartTimeout),
            Recv::Closed => return Err(link.startup_failure()),
        }
    }
}

impl WebAuthHost for LinuxWebAuthHost {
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
        let mut sessions = self.sessions.lock().expect("sessions lock");
        sessions.retain(|_, h| h.live());
        if let Some(handle) = sessions.get(&config.provider_slug) {
            let _ = handle.controls.send(Control::Focus);
            return Ok(());
        }
        let mut link = self.launcher.launch()?;
        let mut attempt = 0;
        while let Err(e) = start(link.as_mut(), &config, &self.options) {
            link.kill();
            // The helper for another WebKitGTK ABI may still run here.
            attempt += 1;
            let next = match e {
                SignInHelperError::WebKitMissing => self.launcher.launch_fallback(attempt),
                _ => None,
            };
            match next {
                Some(Ok(fallback)) => link = fallback,
                _ => return Err(e.into()),
            }
        }
        let (tx, rx) = mpsc::channel();
        let done = Arc::new(AtomicBool::new(false));
        let thread_done = Arc::clone(&done);
        let slug = config.provider_slug.clone();
        let timeouts = self.options.timeouts;
        thread::Builder::new()
            .name(format!("signin-{slug}"))
            .spawn(move || {
                Session::new(&config, delegate, link, rx, timeouts).run();
                thread_done.store(true, Ordering::SeqCst);
            })
            .map_err(|e| WebAuthError::BrowserUnavailable(e.to_string()))?;
        sessions.insert(slug, Handle { controls: tx, done });
        Ok(())
    }

    fn sign_out(&self, provider_slug: &str) {
        // The browser store is ephemeral and private to the helper process:
        // closing the window is the whole sign-out.
        if let Some(handle) = self
            .sessions
            .lock()
            .expect("sessions lock")
            .get(provider_slug)
        {
            let _ = handle.controls.send(Control::SignOut);
        }
    }
}
