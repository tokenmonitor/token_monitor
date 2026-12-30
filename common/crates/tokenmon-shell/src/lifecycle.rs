//! The startup and exit steps the Linux and Windows apps both take. Each app's
//! `run` calls them around what its desktop decides.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use tokenmon_app::app::App;
use tokenmon_app::observe::ObservationLoop;
use tokenmon_app::settings_host::{AppHost, AppSettingsBackend, HostParts};
use tokenmon_app::updates::UpdateService;
use tokenmon_core::polling::TokioSleeper;
use tokenmon_core::{Clock, SystemClock};
use tokenmon_platform::power::{SystemEventSource, SystemWakeGate};
use tokenmon_platform::shell::{
    InstanceLock, IpcClient, LaunchArgs, LoginItemService, ShellVerbService, StartupDecision,
    decide_startup,
};
use tokenmon_ui::settings::{NativeSaveDialog, SettingsViewModel};
use tokio::runtime::{Handle, Runtime};
use tokio::task::JoinHandle;

use crate::ui::with_ui;

/// How long a burst of settings changes is collected before the app follows it.
const SETTLE: Duration = Duration::from_millis(100);

/// Longest the exit waits for blocking scans (transcripts, SQLite) to end.
const RUNTIME_SHUTDOWN: Duration = Duration::from_secs(2);

/// Runs `primary` as the one instance of the app, passing whether to open the
/// panel, or hands over to the instance that is already running.
pub fn run_single_instance(
    launch: LaunchArgs,
    lock: &dyn InstanceLock,
    client: &dyn IpcClient,
    primary: impl FnOnce(bool) -> ExitCode,
) -> ExitCode {
    match decide_startup(launch, lock, client) {
        Ok(StartupDecision::RunPrimary { guard, show_panel }) => {
            let code = primary(show_panel);
            drop(guard);
            code
        }
        Ok(StartupDecision::HandedOff) => ExitCode::SUCCESS,
        Ok(StartupDecision::HandoffFailed(e)) => {
            tracing::error!(error = %e, "could not reach the running instance");
            ExitCode::FAILURE
        }
        Err(e) => {
            tracing::error!(error = %e, "single-instance check failed");
            ExitCode::FAILURE
        }
    }
}

/// The runtime that runs polling and IO beside the UI thread.
///
/// # Errors
/// When the worker threads cannot be started.
pub fn background_runtime() -> std::io::Result<Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
}

/// Follows what changes while the app runs. `events` pauses every loop for
/// sleep and resumes it on wake, and a change in Settings to the update check,
/// the language or the theme applies at once. Dropping the result stops
/// following Settings.
pub fn follow_changes(
    app: &App,
    updates: &UpdateService,
    events: &dyn SystemEventSource,
    handle: &Handle,
) -> [ObservationLoop; 3] {
    events.start(Arc::new(SystemWakeGate::new(
        Arc::new(TokioSleeper),
        handle.clone(),
        app.wake_callbacks(),
    )));
    let checker = Arc::clone(&updates.checker);
    [
        ObservationLoop::start(
            handle,
            app.settings.subscribe(),
            SETTLE,
            false,
            |s| s.checks_for_updates,
            move |_| {
                checker.settings_changed();
            },
        ),
        ObservationLoop::start(
            handle,
            app.settings.subscribe(),
            SETTLE,
            false,
            |s| s.language.clone(),
            move |_| with_ui(|ui| ui.render(false)),
        ),
        ObservationLoop::start(
            handle,
            app.settings.subscribe(),
            SETTLE,
            false,
            |s| s.theme_preference,
            move |_| with_ui(|ui| ui.sync_theme()),
        ),
    ]
}

/// The Settings window's view model over the real services. `login_item`,
/// `desktop_verb` and `confirm` are what the desktop provides.
pub fn settings_view_model(
    app: &App,
    updates: &Arc<UpdateService>,
    version: &str,
    handle: &Handle,
    login_item: Arc<dyn LoginItemService>,
    desktop_verb: Arc<dyn ShellVerbService>,
    confirm: fn(&str) -> bool,
) -> Arc<SettingsViewModel> {
    let host = AppHost::new(HostParts {
        settings: Arc::clone(&app.settings),
        model: Arc::clone(&app.model),
        sessions: Arc::clone(&app.sessions),
        signin: Arc::clone(&app.signin),
        updates: Arc::clone(updates),
        login_item,
        desktop_verb,
        history: app.model.registry().history(),
        version: version.to_owned(),
        tz: Arc::new(|at| SystemClock.local_offset_at(at)),
        handle: handle.clone(),
        quit: Arc::new(|| with_ui(|ui| ui.quit())),
        confirm: Arc::new(confirm),
    });
    Arc::new(SettingsViewModel::new(
        Arc::new(AppSettingsBackend::new(Arc::clone(&app.settings))),
        Arc::new(host),
        Arc::new(NativeSaveDialog),
    ))
}

/// Stops the background work once the event loop has ended, without waiting
/// forever for a blocking scan, and turns how the loop ended into the exit code.
pub fn shut_down(
    runtime: Runtime,
    tasks: &[JoinHandle<()>],
    ran: &Result<(), slint::PlatformError>,
) -> ExitCode {
    for task in tasks {
        task.abort();
    }
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN);
    if ran.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
