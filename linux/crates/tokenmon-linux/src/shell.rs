//! Linux glue: single-instance startup, the status-notifier tray icon, the
//! panel window and the platform collaborators. Decisions live in the portable
//! `tokenmon_app` modules (panel, tray, overview, settings_host) and in this
//! crate's portable modules; this only wires them to the desktop.
//!
//! Threads: a tokio runtime runs polling, IO and the D-Bus tray service; the
//! Slint event loop runs on the main thread and owns the panel window and
//! Settings. Background callbacks (socket server, tray clicks, notification
//! clicks) reach the UI through `slint::invoke_from_event_loop`.

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use slint::ComponentHandle;
use tokenmon_app::app::{App, AppInputs};
use tokenmon_app::overview::{OverviewStore, next_midnight, record_live};
use tokenmon_app::placement::{
    PlacementInput, keep_moved_panel, max_panel_height_dip, place_panel,
};
use tokenmon_app::settings_host::{AppHost, AppSettingsBackend, HostParts};
use tokenmon_app::startup::StartupFailure;
use tokenmon_app::tray::{Rect, TrayController, TrayData, context_menu, menu_command};
use tokenmon_app::updates::UpdateService;
use tokenmon_core::polling::TokioSleeper;
use tokenmon_core::usage::Calendar;
use tokenmon_core::{AppTheme, Clock, ProviderId, SystemClock};
use tokenmon_platform::notify::ActivationHandler;
use tokenmon_platform::power::{SystemEventSource, SystemWakeGate};
use tokenmon_platform::secrets::VaultBacking;
use tokenmon_platform::shell::{
    InstanceState, IpcMessage, LaunchArgs, LoginItemService, StartupDecision, decide_startup,
};
use tokenmon_platform_linux::appearance::{ThemeCallback, system_theme_watcher};
use tokenmon_platform_linux::autostart::DesktopAutostart;
use tokenmon_platform_linux::desktop::{DesktopInfo, SessionType, detect_from_process};
use tokenmon_platform_linux::instance::{FlockInstanceLock, ShowServer, UnixIpcClient};
use tokenmon_platform_linux::locale::system_locale_from_process;
use tokenmon_platform_linux::notify::session_notifier;
use tokenmon_platform_linux::paths::{LinuxPaths, register_owner_only_creator};
use tokenmon_platform_linux::power::system_event_source;
use tokenmon_platform_linux::secrets::secret_service_encryptor;
use tokenmon_platform_linux::webauth::LinuxWebAuthHost;
use tokenmon_provider_opencode::db::DataDirEnv;
use tokenmon_shell::panel_window::PanelWindow;
use tokenmon_shell::platform::ShellPlatform;
use tokenmon_shell::ui::{LOCAL_CLOCK, SHOW_REQUEST, Ui, UiParts, now_and_clock, with_ui};
use tokenmon_ui::settings::bind::{SettingsWindow, refresh};
use tokenmon_ui::settings::{NativeSaveDialog, SettingsViewModel};
use tokenmon_ui::tray_icon::TaskbarTheme;

use crate::anchor::{anchor_from_click, fallback_anchor, panel_always_dark, panel_side_for};
use crate::services::{HttpsOpener, NoDesktopVerb, PRIVACY_NOTE, VAULT_UNAVAILABLE, xdg_open};
use crate::tray_model::{panel_theme, rows};
use crate::updater::{
    DetachedRelauncher, LinuxUpdateInstaller, ProcessScriptRunner, linux_release_source,
};

mod tray;

use tray::{HostState, HostWatch, LinuxTray, TrayCallbacks};

/// How often the UI tick runs (tray state, live panel, rollover).
const TICK: Duration = Duration::from_secs(2);

/// How long to wait for a tray host before concluding the desktop has none
/// and opening the panel as a normal window so the app is never invisible.
const TRAY_HOST_PATIENCE: Duration = Duration::from_secs(12);

/// Longest the exit waits for blocking scans (transcripts, SQLite) to end.
const RUNTIME_SHUTDOWN: Duration = Duration::from_secs(2);

/// What Linux decides for the shared shell, and what its tray needs.
struct LinuxShell {
    desktop: DesktopInfo,
    /// Whether the desktop asks for dark, kept current by the theme watcher.
    system_dark: Arc<AtomicBool>,
    tray: RefCell<Option<LinuxTray>>,
    host_watch: HostWatch,
    started: Instant,
    /// The no-tray notice has been handled (panel shown once).
    no_tray_handled: Cell<bool>,
}

impl LinuxShell {
    /// The glyph colour for the panel the tray icon sits in.
    fn tray_theme(&self, app_theme: AppTheme) -> TaskbarTheme {
        panel_theme(app_theme.is_dark(), panel_always_dark(self.desktop.desktop))
    }
}

impl ShellPlatform for LinuxShell {
    fn system_theme(&self) -> AppTheme {
        if self.system_dark.load(Ordering::Relaxed) {
            AppTheme::Dark
        } else {
            AppTheme::Light
        }
    }

    /// The window manager draws the title bar; only the tray glyph changes.
    fn theme_changed(&self, theme: AppTheme, _settings: Option<&slint::Window>) {
        if let Some(tray) = self.tray.borrow_mut().as_mut() {
            tray.set_theme(self.tray_theme(theme));
        }
    }

    /// Anchors the window near the tray click inside the monitor. A panel the
    /// user moved keeps its place for as long as the app runs, pulled back only
    /// as far as needed to stay whole on its monitor. Wayland compositors place
    /// windows themselves, so no position is requested there.
    fn place(&self, window: &PanelWindow, anchor: Option<Rect>, moved: bool) {
        let (monitor, scale) = monitor(window);
        let dpi = (96.0 * scale).round() as u32;
        if moved {
            window.set_panel_max_height(max_panel_height_dip(monitor.height, dpi));
            if self.desktop.session != SessionType::Wayland {
                let pos = window.window().position();
                let origin = keep_moved_panel((pos.x, pos.y), window.logical_size(), monitor, dpi);
                if origin != (pos.x, pos.y) {
                    window
                        .window()
                        .set_position(slint::PhysicalPosition::new(origin.0, origin.1));
                }
            }
            return;
        }
        let anchor = anchor
            .unwrap_or_else(|| fallback_anchor(monitor, panel_side_for(self.desktop.desktop)));
        window.set_panel_max_height(max_panel_height_dip(monitor.height, dpi));
        let placement = place_panel(&PlacementInput {
            icon: anchor,
            monitor,
            work: monitor,
            dpi,
            logical_size: window.logical_size(),
        });
        if self.desktop.session != SessionType::Wayland {
            window.window().set_position(slint::PhysicalPosition::new(
                placement.origin.0,
                placement.origin.1,
            ));
        }
    }

    /// Hiding and showing again is the one request every window manager
    /// honours.
    fn raise(&self, window: &PanelWindow) -> bool {
        if !window.is_visible() {
            return false;
        }
        window.hide();
        window.show();
        true
    }

    /// Showing the window is enough on Linux.
    fn after_show(&self, _window: &PanelWindow, _in_taskbar: bool) {}

    /// The shown panel always has a taskbar button.
    fn set_taskbar_button(&self, _window: &PanelWindow, _on: bool) {}

    /// The shown panel always has a taskbar button.
    fn restyle_taskbar(&self, _window: &PanelWindow, _on: bool) -> bool {
        false
    }

    fn prepare_settings(&self, window: &SettingsWindow) {
        // No desktop right-click verb exists on Linux.
        window.set_has_desktop_menu(false);
        window.set_platform_privacy_note(tokenmon_core::i18n::tr(PRIVACY_NOTE).as_ref().into());
    }

    fn confirm(&self, question: &str) -> bool {
        crate::dialog::confirm(question)
    }
}

/// The monitor the panel opens on, in physical pixels, and its scale.
fn monitor(window: &PanelWindow) -> (Rect, f32) {
    use slint::winit_030::WinitWindowAccessor;
    let fallback = Rect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };
    window
        .window()
        .with_winit_window(|w| {
            let m = w.current_monitor().or_else(|| w.primary_monitor())?;
            let (p, s) = (m.position(), m.size());
            Some((
                Rect {
                    x: p.x,
                    y: p.y,
                    width: i32::try_from(s.width).unwrap_or(1920),
                    height: i32::try_from(s.height).unwrap_or(1080),
                },
                m.scale_factor() as f32,
            ))
        })
        .flatten()
        .unwrap_or((fallback, window.window().scale_factor()))
}

/// The 2 s tick: re-renders the tray, swaps the menu when the provider set
/// changed, keeps an open panel live, rolls the Overview over at local
/// midnight, records the Overview history and decides what to do when the
/// desktop shows no tray.
fn on_tick(
    ui: &Ui,
    shell: &LinuxShell,
    controller: &mut TrayController<TrayHandleBackend>,
    state: &mut TickState,
) {
    ui.sync_taskbar();
    let (now, clock) = now_and_clock();
    let settings = ui.app.settings.snapshot();
    let used = tokenmon_app::tray::headline_percents(ui.app.model.registry(), &settings);
    let sessions = Arc::clone(&ui.app.sessions);
    let signed_in = move |p: ProviderId| sessions.signed_in(p);
    controller.refresh(
        &TrayData {
            settings: &settings,
            used_percent: &used,
            signed_in: &signed_in,
        },
        tokenmon_ui::tray_icon::TrayIconSize::Px32,
        shell.tray_theme(ui.current_theme()),
    );
    ui.sync_theme();

    let entries = context_menu(&settings);
    if entries != state.menu {
        if let Some(tray) = shell.tray.borrow().as_ref() {
            tray.set_rows(rows(&entries));
        }
        state.menu = entries;
    }
    if now >= state.next_midnight {
        state.next_midnight = next_midnight(now, &Calendar::local(clock));
        ui.state.borrow_mut().reset_offsets();
    }
    record_live(
        &ui.store,
        ui.app.model.registry(),
        &settings,
        &ui.app.sessions,
        now,
        clock,
    );
    ui.app.model.sync_menu_open(ui.is_panel_visible());
    if ui.is_panel_visible() {
        ui.render(false);
    }
    if let Some(window) = ui.settings_window.borrow().as_ref()
        && window.window().is_visible()
    {
        refresh(window, &ui.settings_vm);
    }
    check_tray_host(ui, shell);
}

/// With no tray host after a grace period (GNOME without the AppIndicator
/// extension), the app would be invisible: open the panel as a normal
/// window once and say how to get the tray icon.
fn check_tray_host(ui: &Ui, shell: &LinuxShell) {
    if shell.no_tray_handled.get()
        || shell.host_watch.get() == HostState::Online
        || shell.started.elapsed() < TRAY_HOST_PATIENCE
    {
        return;
    }
    shell.no_tray_handled.set(true);
    tracing::warn!(desktop = %shell.desktop.desktop, "no tray host: showing the panel as a window");
    ui.show_selected();
    crate::dialog::notify_no_tray(shell.desktop.capabilities.tray_package());
}

/// What the periodic tick remembers between runs.
struct TickState {
    menu: Vec<tokenmon_ui::tray_icon::MenuEntry>,
    next_midnight: DateTime<Utc>,
}

/// The tray controller's backend: tooltip updates go to the running tray.
type TrayHandleBackend = tray::TrayProxy;

fn exe_path() -> std::path::PathBuf {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .unwrap_or_default()
}

/// Entry point of the Linux build. Returns the process exit code.
pub fn run(args: &[String], version: &str) -> ExitCode {
    let launch = LaunchArgs::parse_lenient(args.iter().skip(1));
    // Before the first AppPaths: data files are created owner-only.
    register_owner_only_creator();
    let paths = match LinuxPaths::production() {
        Ok(p) => p,
        Err(e) => {
            tracing::error!(error = %e, "no data directories");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = paths.ensure_runtime_dir() {
        tracing::error!(error = %e, "no runtime directory");
        return ExitCode::FAILURE;
    }
    let lock = FlockInstanceLock::new(paths.lock_path());
    let client = UnixIpcClient::new(paths.socket_path());
    match decide_startup(launch, &lock, &client) {
        Ok(StartupDecision::RunPrimary { guard, show_panel }) => {
            let code = run_primary(&paths, show_panel, version);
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

/// Tells the user startup failed, then the caller returns, which releases the
/// single-instance lock.
fn fail(failure: &StartupFailure) -> ExitCode {
    tracing::error!("{}", failure.message());
    crate::dialog::error(&tokenmon_app::startup::failure_title(), &failure.message());
    ExitCode::FAILURE
}

/// Chooses the Slint backend with the window hints the panel needs.
fn select_backend() -> Result<(), slint::PlatformError> {
    use slint::winit_030::winit::platform::x11::{WindowAttributesExtX11, WindowType};
    use slint::winit_030::winit::window::WindowLevel;
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attrs| {
            // Only the frameless panel is a tray popup; Settings is a normal window.
            if attrs.decorations {
                return attrs;
            }
            attrs
                .with_window_level(WindowLevel::AlwaysOnTop)
                .with_x11_window_type(vec![WindowType::Utility])
        })
        .select()
}

fn run_primary(paths: &LinuxPaths, show_panel: bool, version: &str) -> ExitCode {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => return fail(&StartupFailure::Assembly(e.to_string())),
    };
    let enter = runtime.enter();
    // The socket goes up right after the lock so a second launch during the
    // (slower) rest of startup is not refused; a request that arrives before
    // the UI exists is kept in `SHOW_REQUEST`.
    let server = match ShowServer::start(paths.socket_path(), |message| {
        if message == IpcMessage::Show && SHOW_REQUEST.request() {
            with_ui(|ui| ui.show_pending());
        }
    }) {
        Ok(s) => s,
        Err(e) => return fail(&StartupFailure::Pipe(e.to_string())),
    };
    let dir = match paths.ensure_data_dir() {
        Ok(d) => d,
        Err(e) => return fail(&StartupFailure::Assembly(e.to_string())),
    };
    if let Err(e) = select_backend() {
        return fail(&StartupFailure::Assembly(e.to_string()));
    }

    // Notification clicks arrive on the D-Bus task: marshal to the UI thread
    // and open that provider's panel.
    let clicks: ActivationHandler = Arc::new(move |provider: ProviderId| {
        tracing::info!(%provider, "notification clicked");
        with_ui(move |ui| ui.show_tab(provider));
    });
    let notifier: Arc<dyn tokenmon_core::alerts::Notifier> = Arc::new(session_notifier(clicks));

    let app = match App::build(
        AppInputs {
            paths: paths.app_paths(),
            vault: VaultBacking::EncryptedFile(Arc::new(secret_service_encryptor())),
            web_host: Arc::new(LinuxWebAuthHost::new()),
            notifier,
            clock: Arc::new(SystemClock),
            version: version.to_owned(),
            home: std::env::var_os("HOME").map(Into::into),
            claude_config_dir: std::env::var("CLAUDE_CONFIG_DIR").ok(),
            opencode_env: DataDirEnv::from_process(),
        },
        runtime.handle().clone(),
    ) {
        Ok(app) => Rc::new(app),
        Err(e) => return fail(&StartupFailure::Assembly(e.to_string())),
    };
    // Sign-in failures name the keyring, not the Windows data-protection store.
    tokenmon_core::set_platform_vault_message(VAULT_UNAVAILABLE);
    // The saved language, else the system's, before any text is built.
    tokenmon_app::language::init(
        &app.settings,
        &system_locale_from_process(&config_home(paths)),
    );
    let mut tasks = app.launch();
    let exe = exe_path();
    let installer = Arc::new(LinuxUpdateInstaller::new(
        exe.clone(),
        Arc::new(ProcessScriptRunner),
        Arc::new(DetachedRelauncher),
    ));
    let opener = Arc::new(HttpsOpener::new(Arc::new(xdg_open)));
    let updates = match UpdateService::with_http_feed(
        linux_release_source(),
        &app.settings,
        version,
        opener,
        installer,
    ) {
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
    let _theme_observer = tokenmon_app::observe::ObservationLoop::start(
        runtime.handle(),
        app.settings.subscribe(),
        Duration::from_millis(100),
        false,
        |s| s.theme_preference,
        move |_| with_ui(|ui| ui.sync_theme()),
    );

    // The desktop's dark/light setting: the portal when there is one, with the
    // environment, gsettings and KDE's kdeglobals as fallbacks.
    let theme_watcher = system_theme_watcher(config_home(paths));

    // Sleep pauses every loop; wake resumes them once the network is back.
    system_event_source().start(Arc::new(SystemWakeGate::new(
        Arc::new(TokioSleeper),
        runtime.handle().clone(),
        app.wake_callbacks(),
    )));

    let settings_vm = settings_view_model(
        &paths_autostart(paths),
        &exe,
        &app,
        &updates,
        version,
        runtime.handle(),
    );
    let store = Arc::new(OverviewStore::open(&dir));
    let system_dark = Arc::new(AtomicBool::new(theme_watcher.current().is_dark()));
    let shell = Rc::new(LinuxShell {
        desktop: detect_from_process(),
        system_dark: Arc::clone(&system_dark),
        tray: RefCell::new(None),
        host_watch: HostWatch::default(),
        started: Instant::now(),
        no_tray_handled: Cell::new(false),
    });
    let ui = Ui::install(UiParts {
        app: Rc::clone(&app),
        store,
        version: version.to_owned(),
        updates,
        handle: runtime.handle().clone(),
        settings_vm,
        platform: Rc::clone(&shell) as Rc<dyn ShellPlatform>,
        debug_panel: false,
    });

    let on_theme: ThemeCallback = Arc::new(move |theme| {
        system_dark.store(theme.is_dark(), Ordering::Relaxed);
        with_ui(|ui| ui.sync_theme());
    });
    theme_watcher.start(&on_theme);
    let show = SHOW_REQUEST.mark_ready() || show_panel;
    if let Err(failure) = wire_tray(&ui, &shell, runtime.handle(), show) {
        return fail(&failure);
    }

    let result = slint::run_event_loop_until_quit();
    ui.quit();
    // Drop the UI (its timer owns the tray controller) before the process
    // ends, then stop the workers without waiting forever for a blocking scan.
    if let Some(tray) = shell.tray.borrow_mut().take() {
        tray.shutdown();
    }
    Ui::uninstall();
    drop(ui);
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

/// `$XDG_CONFIG_HOME` (the folder that holds `autostart/`).
fn config_home(paths: &LinuxPaths) -> std::path::PathBuf {
    paths
        .autostart_dir()
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_default()
}

fn paths_autostart(paths: &LinuxPaths) -> std::path::PathBuf {
    paths.autostart_file()
}

/// Creates the tray and starts the UI tick.
fn wire_tray(
    ui: &Rc<Ui>,
    shell: &Rc<LinuxShell>,
    runtime: &tokio::runtime::Handle,
    show_panel: bool,
) -> Result<(), StartupFailure> {
    let settings = ui.app.settings.snapshot();
    let entries = context_menu(&settings);
    let callbacks = TrayCallbacks {
        activate: Box::new(|x, y| {
            with_ui(move |ui| {
                // A panel the user moved stays where it was left: the click
                // only updates the anchor used while it has not been moved.
                if let Some(anchor) = anchor_from_click(x, y) {
                    ui.set_anchor(anchor);
                }
                ui.tray_press();
                ui.tray_release();
            });
        }),
        menu: Box::new(|action| {
            with_ui(move |ui| ui.run_command(menu_command(action)));
        }),
    };
    let theme = shell.tray_theme(ui.current_theme());
    let tray = tray::spawn(runtime, rows(&entries), theme, callbacks, &shell.host_watch)
        .map_err(|e| StartupFailure::Tray(e.to_string()))?;
    let proxy = tray.proxy();
    *shell.tray.borrow_mut() = Some(tray);

    let mut controller = TrayController::new(proxy);
    let mut state = TickState {
        menu: entries,
        next_midnight: next_midnight(Utc::now(), &Calendar::local(&LOCAL_CLOCK)),
    };
    let weak = Rc::downgrade(ui);
    let shell = Rc::clone(shell);
    ui.tick.start(slint::TimerMode::Repeated, TICK, move || {
        if let Some(ui) = weak.upgrade() {
            on_tick(&ui, &shell, &mut controller, &mut state);
        }
    });
    if show_panel {
        ui.show_selected();
    }
    ui.sync_taskbar();
    Ok(())
}

/// The Settings window's view model over the real services.
fn settings_view_model(
    autostart_file: &std::path::Path,
    exe: &std::path::Path,
    app: &Rc<App>,
    updates: &Arc<UpdateService>,
    version: &str,
    handle: &tokio::runtime::Handle,
) -> Arc<SettingsViewModel> {
    let login = Arc::new(DesktopAutostart::new(autostart_file, exe));
    // A moved or updated install leaves a stale entry; point it here.
    if login.is_stale().unwrap_or(false) {
        let _ = login.register();
    }
    let host = AppHost::new(HostParts {
        settings: Arc::clone(&app.settings),
        model: Arc::clone(&app.model),
        sessions: Arc::clone(&app.sessions),
        signin: Arc::clone(&app.signin),
        updates: Arc::clone(updates),
        login_item: login as Arc<dyn LoginItemService>,
        desktop_verb: Arc::new(NoDesktopVerb),
        history: app.model.registry().history(),
        version: version.to_owned(),
        tz: Arc::new(|at| SystemClock.local_offset_at(at)),
        handle: handle.clone(),
        quit: Arc::new(|| with_ui(|ui| ui.quit())),
        confirm: Arc::new(crate::dialog::confirm),
    });
    Arc::new(SettingsViewModel::new(
        Arc::new(AppSettingsBackend::new(Arc::clone(&app.settings))),
        Arc::new(host),
        Arc::new(NativeSaveDialog),
    ))
}

#[allow(unused_imports)]
use InstanceState as _;
