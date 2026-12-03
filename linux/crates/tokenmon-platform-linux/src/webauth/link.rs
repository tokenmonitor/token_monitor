//! The connection to the helper: a trait (so tests can stand in for the
//! process) and the real implementation over a child's stdio.

use std::io::{self, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tokenmon_signin_protocol::{HelperMsg, HostMsg, Line, decode, encode, read_line};
use zeroize::Zeroize;

use super::error::{SignInHelperError, classify_startup_failure};
use super::locate::find_helpers_in_environment;

/// What a [`HelperLink::recv`] produced.
#[derive(Debug)]
pub enum Recv {
    /// A message from the helper.
    Msg(HelperMsg),
    /// Nothing arrived within the timeout.
    Timeout,
    /// The helper is gone (exited, crashed or closed its stdout).
    Closed,
}

/// One live helper. Dropping it must leave nothing running.
pub trait HelperLink: Send {
    /// Sends a message; an error means the helper is gone.
    fn send(&mut self, msg: &HostMsg) -> io::Result<()>;

    /// Waits up to `timeout` for the next message.
    fn recv(&mut self, timeout: Duration) -> Recv;

    /// Kills the helper and reaps it. Idempotent.
    fn kill(&mut self);

    /// After the link closed during start-up: the failure's cause, from the
    /// exit status and stderr. The default knows nothing.
    fn startup_failure(&mut self) -> SignInHelperError {
        SignInHelperError::StartFailed("the helper exited".to_owned())
    }
}

/// Starts helpers.
pub trait HelperLauncher: Send + Sync {
    /// Spawns a helper and connects to it.
    fn launch(&self) -> Result<Box<dyn HelperLink>, SignInHelperError>;

    /// Spawns the next helper to try after the previous ones could not start
    /// because WebKitGTK was missing (`attempt` is 1 for the first fallback).
    /// `None` when there is no other helper; the default has none.
    fn launch_fallback(
        &self,
        _attempt: usize,
    ) -> Option<Result<Box<dyn HelperLink>, SignInHelperError>> {
        None
    }
}

/// Launches the real helper executables: `tokenmon-signin` (WebKitGTK 4.1)
/// first, `tokenmon-signin-webkit40` (WebKitGTK 4.0) as the fallback.
#[derive(Debug, Clone, Default)]
pub struct ProcessLauncher {
    /// Fixed helper path (the only candidate); `None` searches (override
    /// variable, next to the executable, `../lib/tokenmon`, `PATH`) at every
    /// launch.
    pub helper: Option<PathBuf>,
}

impl ProcessLauncher {
    fn candidates(&self) -> Vec<PathBuf> {
        match &self.helper {
            Some(path) => vec![path.clone()],
            None => find_helpers_in_environment(),
        }
    }
}

impl HelperLauncher for ProcessLauncher {
    fn launch(&self) -> Result<Box<dyn HelperLink>, SignInHelperError> {
        let path = self
            .candidates()
            .into_iter()
            .next()
            .ok_or(SignInHelperError::HelperMissing)?;
        Ok(Box::new(ProcessLink::spawn(&path)?))
    }

    fn launch_fallback(
        &self,
        attempt: usize,
    ) -> Option<Result<Box<dyn HelperLink>, SignInHelperError>> {
        let path = self.candidates().into_iter().nth(attempt)?;
        Some(ProcessLink::spawn(&path).map(|link| Box::new(link) as Box<dyn HelperLink>))
    }
}

const STDERR_TAIL_BYTES: usize = 4096;

/// A helper child process.
struct ProcessLink {
    child: Child,
    stdin: Option<ChildStdin>,
    rx: Receiver<HelperMsg>,
    stderr: Arc<Mutex<Vec<u8>>>,
    /// The helper's XDG cache and data folders; removed after the kill.
    _scratch: tempfile::TempDir,
}

impl ProcessLink {
    fn spawn(path: &std::path::Path) -> Result<Self, SignInHelperError> {
        let scratch = tempfile::Builder::new()
            .prefix("tokenmon-signin-")
            .tempdir()
            .map_err(|e| SignInHelperError::StartFailed(e.to_string()))?;
        // Keep whatever WebKit or GTK cache writes out of the user's real
        // cache and data folders; the browser store itself is ephemeral.
        let (cache, data) = (scratch.path().join("cache"), scratch.path().join("data"));
        for dir in [&cache, &data] {
            std::fs::create_dir_all(dir)
                .map_err(|e| SignInHelperError::StartFailed(e.to_string()))?;
        }
        let mut child = Command::new(path)
            .env("XDG_CACHE_HOME", &cache)
            .env("XDG_DATA_HOME", &data)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| match e.kind() {
                io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied => {
                    SignInHelperError::HelperMissing
                }
                _ => SignInHelperError::StartFailed(e.to_string()),
            })?;
        let stdout = child.stdout.take().expect("stdout was piped");
        let stderr_pipe = child.stderr.take().expect("stderr was piped");
        let stdin = child.stdin.take();

        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("signin-helper-stdout".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    match read_line(&mut reader) {
                        Ok(Ok(Line::Text(mut text))) => {
                            let parsed = decode::<HelperMsg>(&text);
                            // The line may carry cookies: wipe it.
                            text.zeroize();
                            match parsed {
                                Ok(msg) => {
                                    if tx.send(msg).is_err() {
                                        return;
                                    }
                                }
                                // Position only: the text could quote a secret.
                                Err(e) => tracing::warn!("ignoring a helper line: {e}"),
                            }
                        }
                        Ok(Err(e)) => tracing::warn!("ignoring a helper line: {e}"),
                        Ok(Ok(Line::Eof)) | Err(_) => return,
                    }
                }
            })
            .map_err(|e| SignInHelperError::StartFailed(e.to_string()))?;

        let tail = Arc::new(Mutex::new(Vec::new()));
        let tail_writer = Arc::clone(&tail);
        thread::Builder::new()
            .name("signin-helper-stderr".into())
            .spawn(move || {
                let mut pipe = stderr_pipe;
                let mut chunk = [0u8; 1024];
                while let Ok(n) = pipe.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    let mut tail = tail_writer.lock().expect("stderr tail lock");
                    tail.extend_from_slice(&chunk[..n]);
                    let excess = tail.len().saturating_sub(STDERR_TAIL_BYTES);
                    tail.drain(..excess);
                }
            })
            .map_err(|e| SignInHelperError::StartFailed(e.to_string()))?;

        Ok(Self {
            child,
            stdin,
            rx,
            stderr: tail,
            _scratch: scratch,
        })
    }
}

impl HelperLink for ProcessLink {
    fn send(&mut self, msg: &HostMsg) -> io::Result<()> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| io::Error::from(io::ErrorKind::BrokenPipe))?;
        let mut line = encode(msg);
        line.push('\n');
        stdin.write_all(line.as_bytes())?;
        stdin.flush()
    }

    fn recv(&mut self, timeout: Duration) -> Recv {
        match self.rx.recv_timeout(timeout) {
            Ok(msg) => Recv::Msg(msg),
            Err(RecvTimeoutError::Timeout) => Recv::Timeout,
            Err(RecvTimeoutError::Disconnected) => Recv::Closed,
        }
    }

    fn kill(&mut self) {
        self.stdin.take();
        // Already exited is fine; either way reap it.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn startup_failure(&mut self) -> SignInHelperError {
        self.stdin.take();
        // The helper closed its stdout, so it is exiting; wait briefly for the
        // status, then stop waiting on a wedged one.
        let mut code = None;
        for _ in 0..20 {
            if let Ok(Some(status)) = self.child.try_wait() {
                code = status.code();
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        // Let the stderr reader drain what the exited helper printed.
        thread::sleep(Duration::from_millis(50));
        self.kill();
        let text =
            String::from_utf8_lossy(&self.stderr.lock().expect("stderr tail lock")).into_owned();
        classify_startup_failure(code, &text)
    }
}

impl Drop for ProcessLink {
    fn drop(&mut self) {
        self.kill();
    }
}
