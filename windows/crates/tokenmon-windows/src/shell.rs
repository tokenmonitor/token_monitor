//! Windows glue: single-instance startup, the tray icon, the panel window and
//! the platform collaborators. Decisions live in the portable `tokenmon_app`
//! modules (panel, tray, overview, settings_host); this only wires them to the OS.
//!
//! Threads: a tokio runtime runs polling and IO; the Slint event loop runs on
//! the main thread and owns the tray, the panel window and Settings.
//! Background callbacks (pipe server, toast click, Settings quit) reach the UI
//! through `slint::invoke_from_event_loop`.

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use tokenmon_core::alerts::{Notifier, ThresholdAlert};
use tokenmon_core::polling::TokioSleeper;
use tokenmon_core::storage::AppPaths;
use tokenmon_core::update::UrlOpener;
use tokenmon_core::{AppTheme, Clock, ProviderId, SystemClock};
use tokenmon_platform::power::{SystemEventSource, SystemWakeGate};
use tokenmon_platform::shell::{
    DesktopVerb, IpcMessage, LaunchArgs, LoginItemService, RunKeyLoginItem, StartupDecision,
    decide_startup,
};
use tokenmon_platform::{notify::ToastNotifier, secrets::VaultBacking};
use tokenmon_platform_windows::install::{WindowsUpdateInstaller, handle_startup_args};
use tokenmon_platform_windows::notify::{AumidRegistration, windows::WinRtToastBackend};
use tokenmon_platform_windows::power::windows::WindowsEventSource;
use tokenmon_platform_windows::secrets::{DpapiEncryptor, register_owner_only_permissions};
use tokenmon_platform_windows::shell::windows::{
    MutexInstanceLock, PipeClient, PipeServer, WinRegistry, current_user_pipe_name, open_url,
};
use tokenmon_platform_windows::webauth::WindowsWebAuthHost;
use tokenmon_provider_opencode::db::DataDirEnv;
use tokenmon_ui::settings::bind::SettingsWindow;
use tokenmon_ui::settings::{NativeSaveDialog, SettingsViewModel};
use tokenmon_ui::tray_icon::{MenuAction, MenuEntry, TrayBitmap};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use tokenmon_app::app::{App, AppInputs};
use tokenmon_app::overview::OverviewStore;
use tokenmon_app::placement::{
    PlacementInput, fallback_icon, keep_moved_panel, max_panel_height_dip, place_panel,
    resolve_anchor, scale_px,
};
use tokenmon_app::settings_host::{AppHost, AppSettingsBackend, HostParts, default_desktop_menu};
use tokenmon_app::startup::{StartupFailure, retry};
use tokenmon_app::tray::{
    Rect, TrayBackend, TrayController, TrayData, context_menu, icon_size, menu_command,
};
use tokenmon_app::updates::UpdateService;
use tokenmon_shell::panel_window::{PANEL_WIDTH_DIP, PanelWindow};
use tokenmon_shell::platform::ShellPlatform;
use tokenmon_shell::ui::{SHOW_REQUEST, Ui, UiParts, current, with_ui};

mod display;
mod system;
mod theme;
mod tray_wiring;

use tray_wiring::{TrayIconBackend, tray_menu, wire_tray};

/// Tray icon creation is retried this many times (one second apart) before
/// giving up: right after logon Explorer's taskbar may not exist yet.
const TRAY_ATTEMPTS: u32 = 5;

/// Longest the exit waits for blocking scans (transcripts, SQLite) to end.
const RUNTIME_SHUTDOWN: Duration = Duration::from_secs(2);

/// `--debug-panel`: log the panel placement inputs and outputs, the actual
/// window geometry after showing, and focus and click decisions, to the rolling
/// log in `%LOCALAPPDATA%/TokenMon/logs` (#81).
static DEBUG_PANEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn debug_panel() -> bool {
    DEBUG_PANEL.load(std::sync::atomic::Ordering::Relaxed)
}

/// Opens web pages in the default browser.
struct BrowserOpener;

impl UrlOpener for BrowserOpener {
    fn open(&self, url: &str) {
        // The URL can carry the leaderboard identity, so it is not logged.
        if let Err(e) = open_url(url) {
            tracing::warn!(error = %e, "could not open the page in the browser");
        }
    }
}

fn exe_path() -> std::path::PathBuf {
    std::env::current_exe().unwrap_or_default()
}

/// Logs and drops threshold alerts when WinRT toasts are unavailable.
struct LogNotifier;

impl Notifier for LogNotifier {
    fn deliver(&self, alert: &ThresholdAlert) {
        tracing::warn!(provider = %alert.provider, "alert without toast backend: {}", alert.body());
    }
}

/// What Windows decides for the shared shell.
#[derive(Default)]
struct WindowsShell {
    /// The tray icon, once [`wire_tray`] has created it.
    tray: RefCell<Option<TrayController<TrayIconBackend>>>,
}

impl ShellPlatform for WindowsShell {
    fn system_theme(&self) -> AppTheme {
        theme::app_theme()
    }

    fn theme_changed(&self, theme: AppTheme, settings: Option<&slint::Window>) {
        if let Some(window) = settings {
            theme::style_title_bar(window, theme);
        }
    }

    /// A panel the user moved keeps its place, pulled back only as far as
    /// needed to stay whole inside the work area of the monitor it is on.
    fn place(&self, window: &PanelWindow, anchor: Option<Rect>, moved: bool) {
        if moved {
            keep_moved(window);
        } else {
            place_at_anchor(window, anchor);
        }
        log_actual_geometry(window);
    }

    fn raise(&self, window: &PanelWindow) -> bool {
        if let Some(hwnd) = system::hwnd_of(window.window()) {
            system::bring_to_front(hwnd);
        }
        false
    }

    fn after_show(&self, window: &PanelWindow, in_taskbar: bool) {
        if let Some(hwnd) = system::hwnd_of(window.window()) {
            system::set_taskbar_button(hwnd, in_taskbar);
            let accepted = system::bring_to_front(hwnd);
            if debug_panel() {
                tracing::info!(accepted, "panel: bring to front after show");
            }
        }
    }

    fn set_taskbar_button(&self, window: &PanelWindow, on: bool) {
        if let Some(hwnd) = system::hwnd_of(window.window()) {
            system::set_taskbar_button(hwnd, on);
        }
    }

    /// The taskbar notices a style change only when the window is shown again,
    /// so it is set while the window is hidden.
    fn restyle_taskbar(&self, window: &PanelWindow, on: bool) -> bool {
        window.hide();
        self.set_taskbar_button(window, on);
        window.show();
        true
    }

    /// Settings shows everything Windows supports without a change.
    fn prepare_settings(&self, _window: &SettingsWindow) {}

    /// Settings, the taskbar theme, DPI and icon size all change the render
    /// key; the controller touches the OS only when it changed.
    fn refresh_tray(&self, data: &TrayData<'_>, anchor: Option<Rect>, _theme: AppTheme) {
        if let Some(controller) = self.tray.borrow_mut().as_mut() {
            let anchor = anchor.unwrap_or_else(default_anchor);
            let dpi = display::monitor_at(center(anchor).0, center(anchor).1).dpi;
            controller.refresh(
                data,
                icon_size(display::small_icon_metric(dpi), dpi),
                theme::taskbar_theme(),
            );
        }
    }

    fn set_tray_menu(&self, entries: &[MenuEntry]) {
        if let Some(controller) = self.tray.borrow_mut().as_mut() {
            controller
                .backend_mut()
                .0
                .set_menu(Some(Box::new(tray_menu(entries))));
        }
    }

    /// The notification area is always there.
    fn after_tick(&self, _show: &dyn Fn()) {}

    fn confirm(&self, question: &str) -> bool {
        system::confirm_box(question)
    }
}

/// Anchors the window to the tray icon on the side away from the taskbar,
/// inside the monitor's work area, at that monitor's DPI.
fn place_at_anchor(window: &PanelWindow, anchor: Option<Rect>) {
    let anchor = anchor.unwrap_or_else(default_anchor);
    let facts = display::monitor_at(center(anchor).0, center(anchor).1);
    // Cap the window first so a tall panel scrolls instead of running off
    // the work area; `logical_size` is the full content height and
    // `place_panel` clamps it the same way.
    window.set_panel_max_height(max_panel_height_dip(facts.work.height, facts.dpi));
    let placement = place_panel(&PlacementInput {
        icon: anchor,
        monitor: facts.monitor,
        work: facts.work,
        dpi: facts.dpi,
        logical_size: window.logical_size(),
    });
    window.window().set_position(slint::PhysicalPosition::new(
        placement.origin.0,
        placement.origin.1,
    ));
    if debug_panel() {
        tracing::info!(
            anchor = ?anchor,
            monitor = ?facts.monitor,
            work = ?facts.work,
            dpi = facts.dpi,
            logical_size = ?window.logical_size(),
            edge = ?placement.edge,
            size = ?placement.size,
            gap = placement.gap,
            origin = ?placement.origin,
            clamped = placement.clamped,
            "panel: place"
        );
    }
}

/// `--debug-panel`: what the window really is, to compare with the placement
/// that was computed.
fn log_actual_geometry(window: &PanelWindow) {
    if !debug_panel() {
        return;
    }
    let (size, pos) = (window.window().size(), window.window().position());
    tracing::info!(
        actual_size = ?(size.width, size.height),
        actual_position = ?(pos.x, pos.y),
        scale_factor = window.window().scale_factor(),
        hwnd = ?system::hwnd_of(window.window()),
        "panel: geometry"
    );
}

/// Keeps a moved panel where the user left it, inside the work area of the
/// monitor under its top centre.
fn keep_moved(window: &PanelWindow) {
    let pos = window.window().position();
    let probe_x = pos.x + scale_px(PANEL_WIDTH_DIP, 96) / 2;
    let facts = display::monitor_at(probe_x, pos.y);
    window.set_panel_max_height(max_panel_height_dip(facts.work.height, facts.dpi));
    let origin = keep_moved_panel((pos.x, pos.y), window.logical_size(), facts.work, facts.dpi);
    if origin != (pos.x, pos.y) {
        window
            .window()
            .set_position(slint::PhysicalPosition::new(origin.0, origin.1));
    }
    if debug_panel() {
        tracing::info!(from = ?(pos.x, pos.y), to = ?origin, work = ?facts.work, "panel: keep moved");
    }
}

/// Centre of a rectangle.
fn center(r: Rect) -> (i32, i32) {
    (r.x + r.width / 2, r.y + r.height / 2)
}

/// Where the panel opens when no tray position is known yet (a toast click or
/// `--show` before any tray event): beside the primary taskbar's corner.
fn default_anchor() -> Rect {
    let facts = display::monitor_at(0, 0);
    fallback_icon(facts.monitor, facts.work, facts.dpi)
}

/// Entry point of the Windows build. Returns the process exit code.
pub fn run(args: &[String], version: &str) -> ExitCode {
    let exe = std::env::current_exe().unwrap_or_default();
    // First: wait out a replaced predecessor and tidy update leftovers.
    handle_startup_args(args.iter().map(String::as_str), &exe);
    let launch = LaunchArgs::parse_lenient(args.iter().skip(1));
    DEBUG_PANEL.store(
        args.iter().any(|a| a == "--debug-panel"),
        std::sync::atomic::Ordering::Relaxed,
    );
    if debug_panel() {
        tracing::info!("panel: --debug-panel on (version {version})");
    }
    // A second launch asks the running instance to show its panel; that
    // instance needs foreground rights for the window to come to the front.
    system::allow_any_process_foreground();
    // Before the first AppPaths: data files are created owner-only.
    register_owner_only_permissions();
    let (pipe, client) = match current_user_pipe_name()
        .and_then(|n| PipeClient::for_current_user().map(|c| (n, c)))
    {
        Ok(pair) => pair,
        Err(e) => {
            tracing::error!(error = %e, "no per-user pipe name");
            return ExitCode::FAILURE;
        }
    };
    match decide_startup(launch, &MutexInstanceLock, &client) {
        Ok(StartupDecision::RunPrimary { guard, show_panel }) => {
            let code = run_primary(&pipe, show_panel, version);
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

/// Tells the user startup failed (the app has no console), then the caller
/// returns, which releases the single-instance lock.
fn fail(failure: &StartupFailure) -> ExitCode {
    tracing::error!("{}", failure.message());
    system::error_box(&tokenmon_app::startup::failure_title(), &failure.message());
    ExitCode::FAILURE
}

fn run_primary(pipe: &str, show_panel: bool, version: &str) -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => return fail(&StartupFailure::Assembly(e.to_string())),
    };
    let enter = runtime.enter();
    // The pipe goes up right after the lock so a second launch during the
    // (slower) rest of startup is not refused; a request that arrives before
    // the UI exists is kept in `SHOW_REQUEST`.
    let server = match PipeServer::start(pipe, |message| {
        if message == IpcMessage::Show && SHOW_REQUEST.request() {
            with_ui(|ui| ui.show_pending());
        }
    }) {
        Ok(s) => s,
        Err(e) => return fail(&StartupFailure::Pipe(e.to_string())),
    };
    let paths = match AppPaths::production() {
        Ok(p) => p,
        Err(e) => return fail(&StartupFailure::Assembly(e.to_string())),
    };
    let dir = match paths.directory() {
        Ok(d) => d,
        Err(e) => return fail(&StartupFailure::Assembly(e.to_string())),
    };
    if let Err(e) = AumidRegistration::new(Arc::new(WinRegistry), None).ensure() {
        tracing::warn!(error = %e, "AUMID registration failed; toasts may not show");
    }

    // Toast clicks arrive on a WinRT thread: marshal to the UI thread and open
    // that provider's panel.
    let toast_clicks = Arc::new(move |provider: ProviderId| {
        tracing::info!(%provider, "toast clicked");
        with_ui(move |ui| ui.show_tab(provider));
    });
    let notifier: Arc<dyn Notifier> = match WinRtToastBackend::new() {
        Ok(backend) => Arc::new(ToastNotifier::new(backend, toast_clicks)),
        Err(e) => {
            tracing::warn!(error = %e, "toasts unavailable");
            Arc::new(LogNotifier)
        }
    };

    let app = match App::build(
        AppInputs {
            paths,
            vault: VaultBacking::EncryptedFile(Arc::new(DpapiEncryptor)),
            web_host: Arc::new(WindowsWebAuthHost::new(dir.join("signin"))),
            notifier,
            clock: Arc::new(SystemClock),
            version: version.to_owned(),
            home: std::env::var_os("USERPROFILE").map(Into::into),
            claude_config_dir: std::env::var("CLAUDE_CONFIG_DIR").ok(),
            opencode_env: DataDirEnv::from_process(),
        },
        runtime.handle().clone(),
    ) {
        Ok(app) => Rc::new(app),
        Err(e) => return fail(&StartupFailure::Assembly(e.to_string())),
    };
    // The saved language, else Windows', before any text is built.
    tokenmon_app::language::init(&app.settings, &system::system_locale());
    let mut tasks = app.launch();
    let parts = WindowsUpdateInstaller::production_parts(exe_path(), version);
    let updates = match parts.and_then(|(source, installer)| {
        let opener = Arc::new(BrowserOpener);
        UpdateService::with_http_feed(source, &app.settings, version, opener, installer)
    }) {
        Ok(u) => Arc::new(u),
        Err(e) => return fail(&StartupFailure::Assembly(e)),
    };
    tasks.push(updates.spawn_loop(runtime.handle()));

    // Turning "Check automatically" on or off applies at once.
    let checker = Arc::clone(&updates.checker);
    let _updates_observer = tokenmon_app::observe::ObservationLoop::start(
        runtime.handle(),
        app.settings.subscribe(),
        Duration::from_millis(100),
        false,
        |s| s.checks_for_updates,
        move |_| {
            checker.settings_changed();
        },
    );

    // Choosing a language in Settings redraws the panel in it at once.
    let _language_observer = tokenmon_app::observe::ObservationLoop::start(
        runtime.handle(),
        app.settings.subscribe(),
        Duration::from_millis(100),
        false,
        |s| s.language.clone(),
        move |_| with_ui(|ui| ui.render(false)),
    );

    // Choosing Light, Dark or System in Settings restyles the windows at once.
    let _theme_observer = theme::observe_preference(runtime.handle(), &app.settings);

    // Sleep pauses every loop; wake resumes them once the network is back.
    let events = WindowsEventSource::new();
    events.start(Arc::new(SystemWakeGate::new(
        Arc::new(TokioSleeper),
        runtime.handle().clone(),
        app.wake_callbacks(),
    )));

    let settings_vm = settings_view_model(&app, &updates, version, runtime.handle());
    let store = Arc::new(OverviewStore::open(&dir));
    let shell = Rc::new(WindowsShell::default());
    let ui = Ui::install(UiParts {
        app: Rc::clone(&app),
        store,
        version: version.to_owned(),
        updates,
        handle: runtime.handle().clone(),
        settings_vm,
        platform: Rc::clone(&shell) as Rc<dyn ShellPlatform>,
        debug_panel: debug_panel(),
    });
    // Logoff, shutdown and restart must run the quit path too.
    if let Err(e) = system::create_session_window(|| {
        if let Some(ui) = current() {
            ui.quit();
        }
    }) {
        tracing::warn!(error = %e, "session-end window unavailable; logoff will not flush");
    }
    let show_panel = SHOW_REQUEST.mark_ready() || show_panel;
    if let Err(failure) = wire_tray(&ui, &shell, show_panel) {
        return fail(&failure);
    }
    ui.sync_taskbar();

    let result = slint::run_event_loop_until_quit();
    ui.quit();
    // Drop the UI and the tray icon (so NIM_DELETE runs) before the process
    // ends, then stop the workers without waiting forever for a blocking scan.
    Ui::uninstall();
    drop(ui);
    drop(shell);
    drop(server);
    for t in &tasks {
        t.abort();
    }
    drop(enter);
    runtime.shutdown_timeout(RUNTIME_SHUTDOWN);
    if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The Settings window's view model over the real services.
fn settings_view_model(
    app: &Rc<App>,
    updates: &Arc<UpdateService>,
    version: &str,
    handle: &tokio::runtime::Handle,
) -> Arc<SettingsViewModel> {
    let exe = exe_path().to_string_lossy().into_owned();
    let login = Arc::new(RunKeyLoginItem::new(Arc::new(WinRegistry), exe.clone()));
    // A moved or updated install leaves a stale Run entry; point it here.
    if login.is_stale().unwrap_or(false) {
        let _ = login.register();
    }
    // The desktop right-click menu entry is on by default (added once).
    let verb = Arc::new(DesktopVerb::new(Arc::new(WinRegistry), exe));
    default_desktop_menu(&app.settings, verb.as_ref());
    let host = AppHost::new(HostParts {
        settings: Arc::clone(&app.settings),
        model: Arc::clone(&app.model),
        sessions: Arc::clone(&app.sessions),
        signin: Arc::clone(&app.signin),
        updates: Arc::clone(updates),
        login_item: login as Arc<dyn LoginItemService>,
        desktop_verb: verb,
        history: app.model.registry().history(),
        version: version.to_owned(),
        tz: Arc::new(|at| SystemClock.local_offset_at(at)),
        handle: handle.clone(),
        quit: Arc::new(|| with_ui(|ui| ui.quit())),
        confirm: Arc::new(system::confirm_box),
    });
    Arc::new(SettingsViewModel::new(
        Arc::new(AppSettingsBackend::new(Arc::clone(&app.settings))),
        Arc::new(host),
        Arc::new(NativeSaveDialog),
    ))
}
