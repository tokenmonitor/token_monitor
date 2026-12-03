#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! Single-instance flock and the Unix-socket "show" IPC, with real sockets in temp dirs.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::sync::mpsc;
use std::time::Duration;

use tokenmon_platform::shell::{InstanceLock, InstanceState, IpcClient, IpcMessage};
use tokenmon_platform_linux::instance::{FlockInstanceLock, ShowServer, UnixIpcClient};
use tokenmon_platform_linux::paths::LinuxPaths;

const WAIT: Duration = Duration::from_secs(5);

fn runtime_paths(dir: &std::path::Path) -> LinuxPaths {
    let home = dir.to_str().expect("utf8 path");
    LinuxPaths::from_env(
        |k| match k {
            "HOME" | "XDG_RUNTIME_DIR" => Some(home.into()),
            _ => None,
        },
        1000,
        dir,
    )
    .expect("paths")
}

/// The first acquire is primary, a second is secondary while the guard lives,
/// and the lock is free again once the guard is dropped.
#[test]
fn lock_is_exclusive_until_the_guard_drops() {
    let dir = tempfile::tempdir().expect("tempdir");
    let lock = FlockInstanceLock::new(dir.path().join("lock"));
    let first = lock.try_acquire().expect("first acquire");
    let InstanceState::Primary(guard) = first else {
        panic!("first acquire must be primary");
    };
    let second = FlockInstanceLock::new(dir.path().join("lock"));
    assert!(matches!(
        second.try_acquire().expect("second"),
        InstanceState::Secondary
    ));
    drop(guard);
    assert!(matches!(
        second.try_acquire().expect("third"),
        InstanceState::Primary(_)
    ));
}

/// The lock file is created owner-only (0600).
#[test]
fn lock_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("lock");
    let _state = FlockInstanceLock::new(&path)
        .try_acquire()
        .expect("acquire");
    let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}

/// An unusable lock path is an instance error, not a panic.
#[test]
fn unwritable_lock_path_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let lock = FlockInstanceLock::new(dir.path().join("missing").join("lock"));
    assert!(lock.try_acquire().is_err());
}

/// `from_paths` creates the private runtime directory and locks inside it.
#[test]
fn lock_from_paths_creates_the_runtime_dir() {
    let dir = tempfile::tempdir().expect("tempdir");
    let paths = runtime_paths(dir.path());
    let lock = FlockInstanceLock::from_paths(&paths).expect("lock");
    assert!(matches!(
        lock.try_acquire().expect("acquire"),
        InstanceState::Primary(_)
    ));
    assert!(paths.runtime_dir().is_dir());
}

/// A client's show request reaches the server's handler.
#[test]
fn show_message_reaches_the_server() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sock = dir.path().join("ipc.sock");
    let (tx, rx) = mpsc::channel();
    let _server = ShowServer::start(&sock, move |m| tx.send(m).expect("send")).expect("start");
    UnixIpcClient::new(&sock).send_show().expect("send_show");
    assert_eq!(rx.recv_timeout(WAIT).expect("message"), IpcMessage::Show);
}

/// The client keeps retrying until a primary that is still starting begins listening.
#[test]
fn client_retries_until_the_server_is_up() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sock = dir.path().join("ipc.sock");
    let (tx, rx) = mpsc::channel();
    let late = sock.clone();
    let starter = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        ShowServer::start(&late, move |m| tx.send(m).expect("send")).expect("start")
    });
    let client = UnixIpcClient::new(&sock).with_retries(40, Duration::from_millis(25));
    client.send(&IpcMessage::Show).expect("send");
    let _server = starter.join().expect("starter");
    assert_eq!(rx.recv_timeout(WAIT).expect("message"), IpcMessage::Show);
}

/// With no server the client gives up with an IPC error after its retries.
#[test]
fn client_fails_when_nobody_listens() {
    let dir = tempfile::tempdir().expect("tempdir");
    let client =
        UnixIpcClient::new(dir.path().join("none.sock")).with_retries(2, Duration::from_millis(1));
    assert!(client.send_show().is_err());
}

/// Garbage and oversized messages are ignored and do not stop the server serving the next client.
#[test]
fn bad_messages_do_not_break_the_server() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sock = dir.path().join("ipc.sock");
    let (tx, rx) = mpsc::channel();
    let _server = ShowServer::start(&sock, move |m| tx.send(m).expect("send")).expect("start");
    let mut junk = UnixStream::connect(&sock).expect("connect");
    junk.write_all(b"nonsense\n").expect("write");
    drop(junk);
    let mut big = UnixStream::connect(&sock).expect("connect");
    big.write_all(&[b'a'; 500]).expect("write");
    drop(big);
    UnixIpcClient::new(&sock).send_show().expect("send_show");
    assert_eq!(rx.recv_timeout(WAIT).expect("message"), IpcMessage::Show);
    assert!(rx.try_recv().is_err());
}

/// A client that connects and never sends is dropped after the read deadline and
/// the next client is still served.
#[test]
fn stalled_client_is_dropped() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sock = dir.path().join("ipc.sock");
    let (tx, rx) = mpsc::channel();
    let _server = ShowServer::start(&sock, move |m| tx.send(m).expect("send")).expect("start");
    let _stalled = UnixStream::connect(&sock).expect("connect");
    UnixIpcClient::new(&sock).send_show().expect("send_show");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(10)).expect("message"),
        IpcMessage::Show
    );
}

/// Stopping the server removes the socket file, and a stale socket file from a crash is replaced.
#[test]
fn stop_removes_the_socket_and_stale_sockets_are_replaced() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sock = dir.path().join("ipc.sock");
    std::fs::write(&sock, b"stale").expect("stale file");
    let mut server = ShowServer::start(&sock, |_| {}).expect("start over stale file");
    assert!(sock.exists());
    server.stop();
    assert!(!sock.exists());
}

/// The socket file is owner-only (0600).
#[test]
fn socket_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("tempdir");
    let sock = dir.path().join("ipc.sock");
    let _server = ShowServer::start(&sock, |_| {}).expect("start");
    let mode = std::fs::metadata(&sock).expect("meta").permissions().mode();
    assert_eq!(mode & 0o077, 0);
}
