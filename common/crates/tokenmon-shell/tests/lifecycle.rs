//! The single-instance hand-over and the exit both apps share.
#![allow(missing_docs, clippy::unwrap_used)]

use std::process::ExitCode;
use std::time::Duration;

use tokenmon_platform::shell::{
    FakeInstanceLock, FakeIpc, InstanceLock, InstanceState, IpcMessage, LaunchArgs, ShellError,
};
use tokenmon_shell::lifecycle::{background_runtime, run_single_instance, shut_down};

fn launch(args: &[&str]) -> LaunchArgs {
    LaunchArgs::parse_lenient(args.iter().copied())
}

#[test]
fn test_the_first_instance_runs_and_keeps_the_lock_until_it_ends() {
    let (lock, ipc) = (FakeInstanceLock::new(), FakeIpc::new());
    let code = run_single_instance(launch(&["--show"]), &lock, &ipc, |show_panel| {
        assert!(show_panel);
        assert!(matches!(lock.try_acquire(), Ok(InstanceState::Secondary)));
        ExitCode::from(7)
    });
    assert_eq!(code, ExitCode::from(7));
    assert!(matches!(lock.try_acquire(), Ok(InstanceState::Primary(_))));
    assert_eq!(ipc.received(), []);
}

#[test]
fn test_a_second_launch_asks_the_first_to_show_its_panel() {
    let (lock, ipc) = (FakeInstanceLock::new(), FakeIpc::new());
    let _first = lock.try_acquire().unwrap();
    let code = run_single_instance(launch(&["--show"]), &lock, &ipc, |_| panic!("ran twice"));
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(ipc.received(), [IpcMessage::Show]);
}

#[test]
fn test_a_second_launch_that_cannot_reach_the_first_fails() {
    let (lock, ipc) = (FakeInstanceLock::new(), FakeIpc::unreachable());
    let _first = lock.try_acquire().unwrap();
    let code = run_single_instance(launch(&["--show"]), &lock, &ipc, |_| panic!("ran twice"));
    assert_eq!(code, ExitCode::FAILURE);
}

struct BrokenLock;

impl InstanceLock for BrokenLock {
    fn try_acquire(&self) -> Result<InstanceState, ShellError> {
        Err(ShellError::Instance("no lock".to_owned()))
    }
}

#[test]
fn test_a_lock_that_cannot_be_taken_fails() {
    let code = run_single_instance(launch(&[]), &BrokenLock, &FakeIpc::new(), |_| {
        panic!("ran without the lock")
    });
    assert_eq!(code, ExitCode::FAILURE);
}

#[test]
fn test_shutting_down_stops_the_tasks_and_reports_how_the_loop_ended() {
    for (ran, code) in [
        (Ok(()), ExitCode::SUCCESS),
        (Err(slint::PlatformError::NoPlatform), ExitCode::FAILURE),
    ] {
        let runtime = background_runtime().unwrap();
        // The task holds the sender for as long as it lives.
        let (alive, gone) = std::sync::mpsc::channel::<()>();
        let task = runtime.spawn(async move {
            let _alive = alive;
            std::future::pending::<()>().await;
        });
        assert_eq!(shut_down(runtime, &[task], &ran), code);
        assert_eq!(
            gone.recv_timeout(Duration::from_secs(5)),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
        );
    }
}
