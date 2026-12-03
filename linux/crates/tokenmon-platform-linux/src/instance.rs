//! Single-instance lock and the "show the panel" socket.
//!
//! * [`FlockInstanceLock`]: an exclusive, non-blocking `flock(2)` on
//!   `$XDG_RUNTIME_DIR/tokenmon/lock`. The kernel drops the lock when the
//!   process dies, so a crash never leaves a stale lock.
//! * [`ShowServer`]: the primary instance listens on a Unix socket in the same
//!   private directory and calls a handler for every decoded
//!   [`IpcMessage`]; the wire format and its size and time bounds are the
//!   shared ones from `tokenmon_platform::shell::ipc`.
//! * [`UnixIpcClient`]: what a second launch uses to ask the primary to show
//!   its panel.

use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use rustix::fs::{FlockOperation, flock};
use rustix::io::Errno;
use tokenmon_platform::shell::ipc::{DeadlineRead, READ_DEADLINE};
use tokenmon_platform::shell::{
    InstanceGuard, InstanceLock, InstanceState, IpcClient, IpcMessage, ShellError,
};

use crate::paths::{LinuxPaths, LinuxPathsError};

/// [`InstanceLock`] backed by `flock` on a lock file.
#[derive(Debug, Clone)]
pub struct FlockInstanceLock {
    path: PathBuf,
}

impl FlockInstanceLock {
    /// A lock on `path` (its directory must exist).
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The lock in the user's private runtime directory, creating it.
    ///
    /// # Errors
    /// [`ShellError::Instance`] when the runtime directory is unusable or not private.
    pub fn from_paths(paths: &LinuxPaths) -> Result<Self, ShellError> {
        paths
            .ensure_runtime_dir()
            .map_err(|e: LinuxPathsError| ShellError::Instance(e.to_string()))?;
        Ok(Self::new(paths.lock_path()))
    }
}

impl InstanceLock for FlockInstanceLock {
    fn try_acquire(&self) -> Result<InstanceState, ShellError> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(&self.path)
            .map_err(|e| ShellError::Instance(format!("{}: {e}", self.path.display())))?;
        match flock(&file, FlockOperation::NonBlockingLockExclusive) {
            // The lock lives as long as the open file; the guard owns it.
            Ok(()) => Ok(InstanceState::Primary(InstanceGuard::new(file))),
            Err(Errno::WOULDBLOCK) => Ok(InstanceState::Secondary),
            Err(e) => Err(ShellError::Instance(e.to_string())),
        }
    }
}

/// Reads a socket with a per-read timeout, for `IpcMessage::read_with_deadline`.
struct TimedStream(UnixStream);

impl DeadlineRead for TimedStream {
    fn read_some(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<usize> {
        // macOS refuses SO_RCVTIMEO with EINVAL once the peer has closed its
        // end. Then the read cannot block (it returns the buffered bytes or
        // end of stream), so the failure is safe to ignore.
        let _ = self
            .0
            .set_read_timeout(Some(timeout.max(Duration::from_millis(1))));
        match self.0.read(buf) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Err(io::ErrorKind::TimedOut.into()),
            other => other,
        }
    }
}

/// Binds the socket at `path`, replacing a stale one. Only call this while
/// holding the instance lock: then any socket file left there is dead.
///
/// # Errors
/// [`ShellError::Ipc`] when the socket cannot be created.
pub fn bind_socket(path: &Path) -> Result<UnixListener, ShellError> {
    let ipc = |e: io::Error| ShellError::Ipc(format!("{}: {e}", path.display()));
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(ipc(e)),
    }
    let listener = UnixListener::bind(path).map_err(ipc)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(ipc)?;
    Ok(listener)
}

/// Accepts connections until `stop` is set, calling `on_message` for each
/// valid message. Blocking: run it on a thread or `spawn_blocking`. Peers that
/// send garbage, too much, or nothing in time are dropped.
pub fn serve(listener: &UnixListener, stop: &AtomicBool, on_message: &dyn Fn(IpcMessage)) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else { continue };
        let mut reader = TimedStream(stream);
        match IpcMessage::read_with_deadline(&mut reader, READ_DEADLINE) {
            Ok(message) => on_message(message),
            Err(e) => tracing::debug!(error = %e, "ignored a bad message on the show socket"),
        }
    }
}

/// The primary instance's listener running on its own thread. Dropping it (or
/// [`ShowServer::stop`]) shuts the thread down and removes the socket file.
pub struct ShowServer {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ShowServer {
    /// Binds `path` and starts serving; `on_message` runs on the server thread.
    ///
    /// # Errors
    /// [`ShellError::Ipc`] when the socket cannot be bound or the thread started.
    pub fn start(
        path: impl Into<PathBuf>,
        on_message: impl Fn(IpcMessage) + Send + 'static,
    ) -> Result<Self, ShellError> {
        let path = path.into();
        let listener = bind_socket(&path)?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("tokenmon-show-socket".into())
            .spawn(move || serve(&listener, &flag, &on_message))
            .map_err(|e| ShellError::Ipc(e.to_string()))?;
        Ok(Self {
            path,
            stop,
            thread: Some(thread),
        })
    }

    /// Stops the thread and removes the socket. Also done on drop.
    pub fn stop(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        self.stop.store(true, Ordering::SeqCst);
        // A throwaway connection wakes the blocked `accept`.
        drop(UnixStream::connect(&self.path));
        let _ = thread.join();
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Drop for ShowServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// [`IpcClient`] over the Unix socket.
#[derive(Debug, Clone)]
pub struct UnixIpcClient {
    path: PathBuf,
    attempts: u32,
    delay: Duration,
}

impl UnixIpcClient {
    /// A client for the socket at `path`; it retries for about half a second
    /// while the primary is still starting.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            attempts: 10,
            delay: Duration::from_millis(50),
        }
    }

    /// Overrides the retry policy.
    #[must_use]
    pub fn with_retries(mut self, attempts: u32, delay: Duration) -> Self {
        self.attempts = attempts.max(1);
        self.delay = delay;
        self
    }

    /// Asks the running instance to show its panel.
    ///
    /// # Errors
    /// [`ShellError::Ipc`] when it cannot be reached.
    pub fn send_show(&self) -> Result<(), ShellError> {
        self.send(&IpcMessage::Show)
    }

    fn connect(&self) -> io::Result<UnixStream> {
        let mut last = io::Error::from(io::ErrorKind::NotConnected);
        for attempt in 0..self.attempts {
            if attempt > 0 {
                std::thread::sleep(self.delay);
            }
            match UnixStream::connect(&self.path) {
                Ok(stream) => return Ok(stream),
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

impl IpcClient for UnixIpcClient {
    fn send(&self, message: &IpcMessage) -> Result<(), ShellError> {
        let ipc = |e: io::Error| ShellError::Ipc(e.to_string());
        let mut stream = self.connect().map_err(ipc)?;
        stream.set_write_timeout(Some(READ_DEADLINE)).map_err(ipc)?;
        stream.write_all(&message.encode()).map_err(ipc)
    }
}
