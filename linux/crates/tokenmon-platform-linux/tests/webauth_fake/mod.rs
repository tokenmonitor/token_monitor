//! Shared fixtures: an in-process stand-in for the helper process and a
//! provider-shaped sign-in configuration. No GTK, no network.
#![allow(dead_code)]

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokenmon_core::AuthConfig;
use tokenmon_platform::webauth::cookies::{CapturePolicy, CapturedCookies};
use tokenmon_platform::webauth::{SignInConfig, SignInDelegate};
use tokenmon_platform_linux::webauth::session::SessionTimeouts;
use tokenmon_platform_linux::webauth::{
    HelperLauncher, HelperLink, HostOptions, LinuxWebAuthHost, Recv, SignInHelperError,
};
use tokenmon_signin_protocol::{CookieItem, HelperMsg, HostMsg};

pub const WAIT: Duration = Duration::from_secs(8);

/// The helper's side of a fake link.
pub struct HelperEnd {
    pub tx: Sender<HelperMsg>,
    pub rx: Receiver<HostMsg>,
}

impl HelperEnd {
    /// Blocks until the parent sends a message matching `pred`.
    pub fn expect(&self, what: &str, pred: impl Fn(&HostMsg) -> bool) -> HostMsg {
        loop {
            match self.rx.recv_timeout(WAIT) {
                Ok(m) if pred(&m) => return m,
                Ok(_) => {}
                Err(e) => panic!("fake helper never saw {what}: {e}"),
            }
        }
    }

    /// Plays the start-up handshake: waits for `open`, answers `ready`.
    pub fn handshake(&self) {
        self.expect("open", |m| matches!(m, HostMsg::Open(_)));
        self.tx.send(HelperMsg::Ready).expect("parent alive");
    }
}

pub type Script = Box<dyn FnOnce(HelperEnd) + Send>;

/// Everything a test can observe about the fake helper.
#[derive(Clone, Default)]
pub struct Probe {
    pub sent: Arc<Mutex<Vec<HostMsg>>>,
    pub killed: Arc<AtomicBool>,
    pub launches: Arc<Mutex<u32>>,
}

impl Probe {
    pub fn sent(&self) -> Vec<HostMsg> {
        self.sent.lock().expect("sent lock").clone()
    }
    pub fn was_killed(&self) -> bool {
        self.killed.load(Ordering::SeqCst)
    }
}

struct FakeLink {
    to_helper: Sender<HostMsg>,
    from_helper: Receiver<HelperMsg>,
    probe: Probe,
}

impl HelperLink for FakeLink {
    fn send(&mut self, msg: &HostMsg) -> io::Result<()> {
        self.probe.sent.lock().expect("sent lock").push(msg.clone());
        self.to_helper
            .send(msg.clone())
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))
    }
    fn recv(&mut self, timeout: Duration) -> Recv {
        match self.from_helper.recv_timeout(timeout) {
            Ok(m) => Recv::Msg(m),
            Err(mpsc::RecvTimeoutError::Timeout) => Recv::Timeout,
            Err(mpsc::RecvTimeoutError::Disconnected) => Recv::Closed,
        }
    }
    fn kill(&mut self) {
        self.probe.killed.store(true, Ordering::SeqCst);
    }
}

/// Launches a scripted fake helper (one launch).
pub struct FakeLauncher {
    script: Mutex<Option<Script>>,
    probe: Probe,
}

impl FakeLauncher {
    pub fn new(script: impl FnOnce(HelperEnd) + Send + 'static) -> (Arc<Self>, Probe) {
        let probe = Probe::default();
        (
            Arc::new(Self {
                script: Mutex::new(Some(Box::new(script))),
                probe: probe.clone(),
            }),
            probe,
        )
    }
}

impl HelperLauncher for FakeLauncher {
    fn launch(&self) -> Result<Box<dyn HelperLink>, SignInHelperError> {
        *self.probe.launches.lock().expect("launches lock") += 1;
        let script = self
            .script
            .lock()
            .expect("script lock")
            .take()
            .ok_or(SignInHelperError::HelperMissing)?;
        let (to_helper, helper_rx) = mpsc::channel();
        let (helper_tx, from_helper) = mpsc::channel();
        std::thread::spawn(move || {
            script(HelperEnd {
                tx: helper_tx,
                rx: helper_rx,
            });
        });
        Ok(Box::new(FakeLink {
            to_helper,
            from_helper,
            probe: self.probe.clone(),
        }))
    }
}

/// Launches scripted fake helpers one after the other: the first for
/// `launch`, the next ones for `launch_fallback` (the 4.1 helper, then the 4.0
/// one).
pub struct SequenceLauncher {
    scripts: Mutex<Vec<Option<Script>>>,
    probe: Probe,
}

impl SequenceLauncher {
    pub fn new(scripts: Vec<Script>) -> (Arc<Self>, Probe) {
        let probe = Probe::default();
        (
            Arc::new(Self {
                scripts: Mutex::new(scripts.into_iter().map(Some).collect()),
                probe: probe.clone(),
            }),
            probe,
        )
    }

    fn start(&self, index: usize) -> Option<Result<Box<dyn HelperLink>, SignInHelperError>> {
        let script = self
            .scripts
            .lock()
            .expect("scripts lock")
            .get_mut(index)?
            .take()?;
        *self.probe.launches.lock().expect("launches lock") += 1;
        let (to_helper, helper_rx) = mpsc::channel();
        let (helper_tx, from_helper) = mpsc::channel();
        std::thread::spawn(move || {
            script(HelperEnd {
                tx: helper_tx,
                rx: helper_rx,
            });
        });
        Some(Ok(Box::new(FakeLink {
            to_helper,
            from_helper,
            probe: self.probe.clone(),
        })))
    }
}

impl HelperLauncher for SequenceLauncher {
    fn launch(&self) -> Result<Box<dyn HelperLink>, SignInHelperError> {
        self.start(0)
            .unwrap_or(Err(SignInHelperError::HelperMissing))
    }

    fn launch_fallback(
        &self,
        attempt: usize,
    ) -> Option<Result<Box<dyn HelperLink>, SignInHelperError>> {
        self.start(attempt)
    }
}

/// A launcher whose helper cannot be found.
pub struct MissingLauncher;

impl HelperLauncher for MissingLauncher {
    fn launch(&self) -> Result<Box<dyn HelperLink>, SignInHelperError> {
        Err(SignInHelperError::HelperMissing)
    }
}

pub fn timeouts() -> SessionTimeouts {
    SessionTimeouts {
        startup: Duration::from_secs(2),
        lifetime: Duration::from_secs(20),
        close_grace: Duration::from_millis(300),
    }
}

pub fn host(launcher: Arc<dyn HelperLauncher>, timeouts: SessionTimeouts) -> LinuxWebAuthHost {
    LinuxWebAuthHost::with_launcher(launcher, HostOptions { timeouts })
}

fn is_claude(host: &str) -> bool {
    let h = host.trim_start_matches('.').to_lowercase();
    h == "claude.ai" || h.ends_with(".claude.ai")
}

/// A Claude-shaped provider: `auth.claude.ai` is the identity host, `/new`
/// the return page, `sessionkey` the session cookie.
pub fn config() -> SignInConfig {
    let auth = AuthConfig {
        store_filename_prefix: "claude_auth_".into(),
        log_category: "claude".into(),
        hosts: vec![],
        sign_out_hosts: vec!["claude.ai".into()],
        extra_store_keys: vec![],
        preferred_session_cookies: vec!["sessionkey".into()],
        essential_cookie_names: vec!["sessionkey".into(), "lastactiveorg".into()],
        essential_cookie_prefixes: vec![],
        account_identity_cookie: None,
        max_attempts: 2,
        retry_delay: Duration::from_millis(10),
        failure_message: "No session yet.".into(),
    };
    SignInConfig {
        provider_slug: "claude".into(),
        title: "Sign in to Claude".into(),
        subtitle: "Sign in to your Claude account.".into(),
        start_url: "https://claude.ai/new".into(),
        return_delay: Duration::from_millis(20),
        is_auth_host: Arc::new(|host, _| host == "auth.claude.ai"),
        is_return_page: Arc::new(|u| u.host_str() == Some("claude.ai") && u.path() == "/new"),
        policy: CapturePolicy::new(auth, Arc::new(is_claude)),
    }
}

pub fn cookie(name: &str, value: &str, http_only: bool) -> CookieItem {
    CookieItem {
        name: name.into(),
        value: value.into(),
        domain: ".claude.ai".into(),
        path: "/".into(),
        secure: true,
        http_only,
        expires_unix: None,
    }
}

/// Records delegate callbacks as short strings on a channel (never values).
pub struct Recorder {
    tx: Mutex<Sender<String>>,
    pub adopt_result: Mutex<Result<Option<String>, String>>,
}

impl Recorder {
    pub fn new() -> (Arc<Self>, Receiver<String>) {
        let (tx, rx) = mpsc::channel();
        (
            Arc::new(Self {
                tx: Mutex::new(tx),
                adopt_result: Mutex::new(Ok(Some("me@example.com".into()))),
            }),
            rx,
        )
    }
    fn note(&self, s: String) {
        let _ = self.tx.lock().expect("recorder lock").send(s);
    }
}

impl SignInDelegate for Recorder {
    fn on_returned(&self, url: &str) {
        self.note(format!("returned {url}"));
    }
    fn adopt(&self, c: CapturedCookies) -> Result<Option<String>, String> {
        let names: Vec<String> = c
            .cookies
            .iter()
            .map(|c| {
                format!(
                    "{}:{}",
                    c.name,
                    if c.http_only { "httponly" } else { "plain" }
                )
            })
            .collect();
        self.note(format!("adopt {}", names.join(",")));
        self.adopt_result.lock().expect("recorder lock").clone()
    }
    fn on_complete(&self) {
        self.note("complete".into());
    }
    fn on_closed(&self) {
        self.note("closed".into());
    }
}

/// Waits for the delegate event `what`, skipping others.
pub fn wait_for(rx: &Receiver<String>, what: &str) {
    loop {
        match rx.recv_timeout(WAIT) {
            Ok(e) if e.starts_with(what) => return,
            Ok(_) => {}
            Err(e) => panic!("delegate never saw {what}: {e}"),
        }
    }
}

/// Collects delegate events until `closed`.
pub fn events_until_closed(rx: &Receiver<String>) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let e = rx.recv_timeout(WAIT).expect("delegate saw closed");
        let done = e == "closed";
        out.push(e);
        if done {
            return out;
        }
    }
}
