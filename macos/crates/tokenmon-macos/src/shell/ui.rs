//! The application: wires the shared `tokenmon_app::App` (providers,
//! polling, view models) to a status item and the Slint panel.
//!
//! Threads: a tokio runtime runs polling and IO; the Slint/winit event loop
//! owns the main thread, the status item and the panel.
#![allow(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::process::ExitCode;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSScreen};
use slint::ComponentHandle;
use tokenmon_app::app::{App, AppInputs};
use tokenmon_app::overview::{OverviewStore, record_live};
use tokenmon_app::panel::{Action, PanelState, PanelView, ViewEnv, build_view, commit_api_key};
use tokenmon_app::settings_host::{AppHost, AppSettingsBackend, HostParts};
use tokenmon_app::tray::{MenuCommand, context_menu, menu_command};
use tokenmon_app::tray::{headline_percents, menu_bar_content};
use tokenmon_app::updates::UpdateService;
use tokenmon_core::polling::TokioSleeper;
use tokenmon_core::storage::AppPaths;
use tokenmon_core::{AppTheme, Clock, ProviderId, SystemClock};
use tokenmon_platform::power::{SystemEventSource, SystemWakeGate};
use tokenmon_platform::secrets::VaultBacking;
use tokenmon_platform::webauth::{FakeWebAuthHost, WebAuthHost};
use tokenmon_provider_opencode::db::DataDirEnv;
use tokenmon_ui::panels::common::UpdatePillVm;
use tokenmon_ui::panels::events::{PanelEvent, PanelHandler};
use tokenmon_ui::panels::overview::OverviewCardVm;
use tokenmon_ui::panels::switcher::{RowVm, build_switcher, name_pool_tabs};
use tokenmon_ui::settings::bind::{
    SettingsWindow, apply_theme, create_settings_window, refresh, select_opening_tab,
};
use tokenmon_ui::settings::{NativeSaveDialog, SettingsViewModel};
use tokenmon_ui::tray_icon::MenuEntry;
use tokenmon_ui::tray_icon::{BarSegment, TrayContent};

use super::appkit_status;
use super::keychain_mac::KeychainVaultStore;
use super::login_item_mac::MainAppLoginItem;
use super::notify_mac::MacNotifier;
use super::panel::PanelWindow;
use super::power_mac::MacEventSource;
use super::status_item::{MenuRow, StatusItem};
use super::webauth_mac::MacWebAuthHost;
use crate::bundle;
use crate::credentials::{self, LoadedKey};
use crate::mock::MockOpenRouter;
use crate::options::Options;
use crate::placement::place_under;
use crate::prefs::SwiftPrefs;
use crate::secrets::EphemeralEncryptor;
use crate::services::{BetaDesktopVerb, HttpsOpener};
use crate::status_layout::{Chrome, StatusMode};
use crate::update::MacUpdateInstaller;
use tokenmon_platform::secrets::PrimedStore;

/// How often the UI tick runs (status image, live panel).
const TICK: Duration = Duration::from_secs(2);

/// A focus loss this soon before a status-item click means that click is what
/// took focus away: it should close the panel, not reopen it.
const REOPEN_GUARD: Duration = Duration::from_millis(400);

struct Ui {
    mtm: MainThreadMarker,
    options: Options,
    app: Rc<App>,
    store: Arc<OverviewStore>,
    version: String,
    status: RefCell<Option<StatusItem>>,
    /// Opens the panel when TokenMon is launched again while it runs (Dock
    /// icon, Finder, Spotlight); kept alive here for the app's lifetime.
    reopen: RefCell<Option<objc2::rc::Retained<super::reopen::ReopenHandler>>>,
    panel: RefCell<Option<Rc<PanelWindow>>>,
    state: RefCell<PanelState>,
    rows: RefCell<Vec<RowVm>>,
    cards: RefCell<Vec<OverviewCardVm>>,
    last_status_key: RefCell<String>,
    /// Each provider's clickable span in the current status image.
    status_regions: RefCell<Vec<crate::status_layout::Region>>,
    focus_lost_at: Cell<Option<Instant>>,
    /// Where the status item was when the panel opened. The panel stays under
    /// this spot until it closes: the item's live frame moves while its image
    /// is replaced, which would drag the open panel with it.
    open_anchor: Cell<Option<crate::placement::AppKitRect>>,
    /// Left edge and top edge (AppKit) the open panel is pinned to; `None`
    /// while it is hidden.
    pinned: Rc<Cell<Option<(f64, f64)>>>,
    /// The native resize observer that keeps the top edge pinned is installed.
    pin_installed: Cell<bool>,
    /// The panel has been key since it was last shown (winit reports a
    /// spurious `Focused(false)` while the window opens).
    was_focused: Cell<bool>,
    settings_vm: Arc<SettingsViewModel>,
    updates: Arc<UpdateService>,
    handle: tokio::runtime::Handle,
    settings_window: RefCell<Option<Rc<SettingsWindow>>>,
    menu_entries: RefCell<Vec<MenuEntry>>,
    tick: slint::Timer,
    me: RefCell<Weak<Ui>>,
}

fn env_lookup(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn read_file(path: &std::path::Path) -> Result<String, std::io::Error> {
    std::fs::read_to_string(path)
}

/// Runs the app; returns when the event loop ends.
pub fn run(mtm: MainThreadMarker, options: &Options) -> ExitCode {
    // Local figures read "This Mac" / "on this Mac".
    tokenmon_core::usage::UsageSource::set_computer_name("Mac");
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
        eprintln!("HOME is not set");
        return ExitCode::FAILURE;
    };
    // The mock and its base-URL variable come first: the variable is read when
    // the registry is built, and `set_var` is only sound before other threads.
    let mock = if options.mock_openrouter {
        match MockOpenRouter::start() {
            Ok(m) => {
                // SAFETY: no other thread exists yet (the runtime is built after this).
                unsafe {
                    std::env::set_var(
                        tokenmon_app::providers::OPENROUTER_BASE_URL_ENV,
                        m.base_url(),
                    );
                }
                Some(m)
            }
            Err(e) => {
                eprintln!("mock server failed: {e}");
                return ExitCode::FAILURE;
            }
        }
    } else {
        None
    };
    let key = match key_for_run(options.mock_openrouter) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("tokenmon-macos: {e}");
            return ExitCode::FAILURE;
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    let _enter = runtime.enter();
    let real = !options.mock_openrouter;
    // A mock run rewrites settings for its demo, so it never shares the real
    // data folder.
    let moved = real.then(|| bundle::move_legacy_data_dir(&home));
    let base = if real {
        bundle::data_base_dir(&home)
    } else {
        bundle::mock_data_base_dir(&std::env::temp_dir())
    };
    let paths = AppPaths::new(base);
    let Ok(dir) = paths.directory() else {
        eprintln!("cannot create the data directory");
        return ExitCode::FAILURE;
    };
    init_tracing(&dir);
    match moved {
        Some(Ok(true)) => tracing::info!("moved the beta data folder"),
        Some(Err(e)) => tracing::warn!(error = %e, "could not move the beta data folder"),
        _ => {}
    }
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "TokenMon started");
    let keychain = (real && !options.no_keychain)
        .then(|| Arc::new(PrimedStore::new(KeychainVaultStore::shared_item())));
    if let Some(store) = &keychain {
        explain_keychain_access(mtm, &paths, &dir, env!("CARGO_PKG_VERSION"), store);
    }
    let Some(vault) = vault_backing(keychain, &dir) else {
        return ExitCode::FAILURE;
    };
    if real {
        import_swift_history_once(&home, &dir);
    }
    let version = env!("CARGO_PKG_VERSION").to_owned();
    let exe = std::env::current_exe().unwrap_or_default();
    let notifier = Arc::new(MacNotifier::new(crate::update::bundle_of(&exe).is_some()));
    // Isolated runs never open provider pages.
    let web_host: Arc<dyn WebAuthHost> = if real {
        Arc::new(MacWebAuthHost::new())
    } else {
        Arc::new(FakeWebAuthHost::default())
    };
    let app = match App::build(
        AppInputs {
            paths,
            vault,
            web_host,
            notifier: notifier.clone(),
            clock: Arc::new(SystemClock),
            version: version.clone(),
            // Real mode reads local usage logs (Claude/Codex/OpenCode);
            // the mock run stays isolated from the developer's data.
            home: real.then(|| home.clone()),
            claude_config_dir: real
                .then(|| std::env::var("CLAUDE_CONFIG_DIR").ok())
                .flatten(),
            opencode_env: if real {
                DataDirEnv::from_process()
            } else {
                DataDirEnv::default()
            },
        },
        runtime.handle().clone(),
    ) {
        Ok(a) => Rc::new(a),
        Err(e) => {
            eprintln!("app assembly failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    // The saved language, else the system's, before any text is built.
    tokenmon_app::language::init(&app.settings, &super::locale_mac::system_locale());
    if real {
        import_swift_prefs_once(&dir, &app);
        if let Some(p) = options
            .panel_tab
            .as_deref()
            .and_then(|t| t.parse::<ProviderId>().ok())
        {
            app.settings.set_selected_provider(p);
        }
    } else {
        configure_settings(&app, options.panel_tab.as_deref());
    }
    seed_key(&app, key.as_ref());
    if real {
        notifier.request_authorization();
    }
    let _tasks = app.launch();
    if real && !options.no_keychain && options.send_leaderboard_history {
        app.send_leaderboard_history();
    }
    // Sleep pauses every loop; wake resumes them once the network is back.
    let events = MacEventSource::new();
    events.start(Arc::new(SystemWakeGate::new(
        Arc::new(TokioSleeper),
        runtime.handle().clone(),
        app.wake_callbacks(),
    )));
    let updates = match MacUpdateInstaller::production_parts(&exe, bundle::BUNDLE_ID, &version)
        .and_then(|(source, installer)| {
            UpdateService::with_http_feed(
                source,
                &app.settings,
                &version,
                Arc::new(HttpsOpener::new(Arc::new(|url| {
                    let _ = std::process::Command::new("open").arg(url).spawn();
                }))),
                installer,
            )
        }) {
        Ok(u) => Arc::new(u),
        Err(e) => {
            eprintln!("update service: {e}");
            return ExitCode::FAILURE;
        }
    };
    // Isolated runs make no update requests.
    let _update_loop = real.then(|| updates.spawn_loop(runtime.handle()));
    let settings_vm = settings_view_model(&app, &updates, &version, runtime.handle());

    let selected = app.settings.snapshot().selected_provider;
    let ui = Rc::new(Ui {
        mtm,
        options: options.clone(),
        store: Arc::new(OverviewStore::open(&dir)),
        app,
        version,
        status: RefCell::new(None),
        reopen: RefCell::new(None),
        panel: RefCell::new(None),
        state: RefCell::new(PanelState::new(selected)),
        rows: RefCell::new(Vec::new()),
        cards: RefCell::new(Vec::new()),
        last_status_key: RefCell::new(String::new()),
        status_regions: RefCell::new(Vec::new()),
        focus_lost_at: Cell::new(None),
        open_anchor: Cell::new(None),
        pinned: Rc::new(Cell::new(None)),
        pin_installed: Cell::new(false),
        was_focused: Cell::new(false),
        settings_vm,
        updates: Arc::clone(&updates),
        handle: runtime.handle().clone(),
        settings_window: RefCell::new(None),
        menu_entries: RefCell::new(Vec::new()),
        tick: slint::Timer::default(),
        me: RefCell::new(Weak::new()),
    });
    *ui.me.borrow_mut() = Rc::downgrade(&ui);

    let boot = Rc::clone(&ui);
    slint::Timer::single_shot(Duration::ZERO, move || boot.start());
    let result = slint::run_event_loop_until_quit();
    ui.app.model.quit();
    drop(ui);
    runtime.shutdown_timeout(Duration::from_secs(2));
    if let Some(m) = &mock {
        println!(
            "mock-openrouter: requests={} bearer_seen={}",
            m.requests(),
            m.saw_bearer()
        );
    }
    if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Logs to stderr and to `<data dir>/logs/tokenmon.log` (rolled at 1 MiB, 5
/// files): an app opened from Finder or the Dock has no stderr anyone reads.
/// `TOKENMON_LOG` overrides the `info` level. Also records panics.
fn init_tracing(data_dir: &std::path::Path) {
    use tokenmon_app::logging::{
        DEFAULT_MAX_FILE_BYTES, DEFAULT_MAX_FILES, LogWriter, RollingFile, log_dir,
    };
    use tracing_subscriber::prelude::*;
    let filter = tracing_subscriber::EnvFilter::try_from_env("TOKENMON_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let file = RollingFile::open(
        &log_dir(data_dir),
        DEFAULT_MAX_FILE_BYTES,
        DEFAULT_MAX_FILES,
    )
    .map_err(|e| eprintln!("no log file: {e}"))
    .ok()
    .map(|f| {
        let writer = LogWriter::new(Arc::new(f));
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(move || writer.clone())
    });
    let _ = tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(file)
        .try_init();
    tokenmon_app::logging::install_panic_hook();
}

/// The key to seed: a dummy for the mock, else the one entered by hand.
fn key_for_run(mock: bool) -> Result<Option<LoadedKey>, credentials::CredentialError> {
    if mock {
        // Not a secret: the mock accepts any bearer token.
        return Ok(Some(credentials::LoadedKey::mock(
            "sk-or-v1-mock-not-a-secret",
        )));
    }
    credentials::load_openrouter_key(&env_lookup, &read_file)
}

fn configure_settings(app: &App, tab: Option<&str>) {
    let only: BTreeSet<ProviderId> = [ProviderId::OpenRouter].into_iter().collect();
    let _ = app.settings.set_enabled_providers(&only);
    app.settings.set_selected_provider(ProviderId::OpenRouter);
    app.settings.set_show_selected_provider_in_menu_bar(true);
    if let Some(p) = tab.and_then(|t| t.parse::<ProviderId>().ok()) {
        app.settings.set_selected_provider(p);
    }
}

fn seed_key(app: &App, key: Option<&LoadedKey>) {
    let Some(k) = key else {
        tracing::info!(
            "no credentials: set {} or {} (or use --mock-openrouter)",
            credentials::OPENROUTER_KEY_ENV,
            credentials::OPENROUTER_KEY_FILE_ENV
        );
        return;
    };
    match app.sessions.openrouter.save_api_key(k.expose()) {
        Ok(()) => tracing::info!(source = ?k.source, "OpenRouter key loaded (value not logged)"),
        Err(e) => tracing::error!(error = %e, "OpenRouter key refused"),
    }
}

/// Before the first Keychain access (which can make macOS ask for the Mac's
/// password), says why in plain words, unless the user opted out or this very
/// build already read the vault without trouble. Then it reads the vault
/// through `store`, so macOS's prompt comes right after the explanation and
/// the vault reuses that read instead of asking again, and remembers the
/// build when the read worked. The saved language is applied first so the
/// text is in it.
fn explain_keychain_access(
    mtm: MainThreadMarker,
    paths: &AppPaths,
    dir: &std::path::Path,
    version: &str,
    store: &PrimedStore<KeychainVaultStore>,
) {
    let exe = std::env::current_exe().unwrap_or_default();
    let build = crate::keychain_notice::build_id(&exe, version);
    if crate::keychain_notice::access_known(dir, &build) {
        return;
    }
    if crate::keychain_notice::should_show(dir) {
        if let Ok(file) = tokenmon_core::settings::SettingsFile::in_app_directory(paths) {
            let settings = tokenmon_core::settings::AppSettings::new(Arc::new(file));
            tokenmon_app::language::init(&settings, &super::locale_mac::system_locale());
        }
        if super::confirm_mac::explain(mtm, &crate::keychain_notice::notice())
            && let Err(e) = crate::keychain_notice::hide_from_now_on(dir)
        {
            tracing::warn!(error = %e, "could not save the choice to hide the Keychain notice");
        }
    }
    // The read that may show macOS's password prompt.
    if store.prime().is_ok()
        && let Err(e) = crate::keychain_notice::remember_access(dir, &build)
    {
        tracing::warn!(error = %e, "could not remember the Keychain access");
    }
}

/// The shared Keychain item (`keychain`), or for an isolated run (mock or
/// `--no-keychain`) a vault file sealed with a key that lives only in this
/// process.
fn vault_backing(
    keychain: Option<Arc<PrimedStore<KeychainVaultStore>>>,
    dir: &std::path::Path,
) -> Option<VaultBacking> {
    if let Some(store) = keychain {
        return Some(VaultBacking::Store(store));
    }
    // A blob from an earlier run can never be decrypted again and would leave
    // the vault "unavailable".
    for stale in ["vault.bin", "vault_pending_removals.json"] {
        let _ = std::fs::remove_file(dir.join(stale));
    }
    match EphemeralEncryptor::random() {
        Ok(e) => Some(VaultBacking::EncryptedFile(Arc::new(e))),
        Err(e) => {
            eprintln!("no entropy for the vault key: {e}");
            None
        }
    }
}

/// First run only: copies the Swift app's usage history (Daily Budget deltas, the
/// Claude token ledger, Grok history) so the bars and totals match. Read-only on
/// the Swift side; no credentials are involved.
fn import_swift_history_once(home: &std::path::Path, dir: &std::path::Path) {
    let marker = dir.join("swift-history-imported");
    if marker.exists() {
        return;
    }
    let source = home.join("Library/Application Support/TokenMon");
    match crate::history_import::import_history(&source, dir) {
        Ok(report) => {
            tracing::info!(copied = ?report.copied, failed = ?report.failed, "imported the Swift app's usage history (read-only)");
        }
        Err(e) => tracing::info!(error = %e, "no Swift usage history to import"),
    }
    let _ = std::fs::write(marker, b"");
}

/// The Swift app's `UserDefaults` as JSON, read through `defaults` (read-only).
fn swift_prefs_json() -> Option<String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let exported = Command::new("defaults")
        .args(["export", "com.modelmonitor.app", "-"])
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let mut convert = Command::new("plutil")
        .args(["-convert", "json", "-o", "-", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    convert.stdin.take()?.write_all(&exported.stdout).ok()?;
    let out = convert.wait_with_output().ok()?;
    String::from_utf8(out.stdout).ok()
}

/// First run only: adopt the Swift app's enabled providers, selected tab and
/// menu-bar graphs so the app opens with the same tabs.
fn import_swift_prefs_once(dir: &std::path::Path, app: &App) {
    import_swift_order_once(dir, app);
    let marker = dir.join("swift-prefs-imported");
    if marker.exists() {
        return;
    }
    if let Some(prefs) = swift_prefs_json().and_then(|j| SwiftPrefs::from_json(&j)) {
        prefs.apply(&app.settings);
        tracing::info!(enabled = ?prefs.enabled, "imported the Swift app's provider preferences");
    }
    let _ = std::fs::write(marker, b"");
}

/// Adopts the Swift app's tab order once. Kept apart from the first import so
/// an install that already imported the other preferences still picks it up.
fn import_swift_order_once(dir: &std::path::Path, app: &App) {
    let marker = dir.join("swift-provider-order-imported");
    if marker.exists() {
        return;
    }
    if let Some(prefs) = swift_prefs_json().and_then(|j| SwiftPrefs::from_json(&j)) {
        prefs.apply_order(&app.settings);
        tracing::info!(order = ?prefs.order, "imported the Swift app's tab order");
    }
    let _ = std::fs::write(marker, b"");
}

/// The Settings window's view model over the real services.
fn settings_view_model(
    app: &Rc<App>,
    updates: &Arc<UpdateService>,
    version: &str,
    handle: &tokio::runtime::Handle,
) -> Arc<SettingsViewModel> {
    let host = AppHost::new(HostParts {
        settings: Arc::clone(&app.settings),
        model: Arc::clone(&app.model),
        sessions: Arc::clone(&app.sessions),
        signin: Arc::clone(&app.signin),
        updates: Arc::clone(updates),
        login_item: Arc::new(MainAppLoginItem),
        desktop_verb: Arc::new(BetaDesktopVerb),
        history: app.model.registry().history(),
        version: version.to_owned(),
        tz: Arc::new(|at| SystemClock.local_offset_at(at)),
        handle: handle.clone(),
        quit: Arc::new(|| {
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        }),
        confirm: Arc::new(|question| {
            // Slint callbacks run on the main thread, where the alert belongs.
            objc2::MainThreadMarker::new()
                .is_some_and(|mtm| super::confirm_mac::confirm(mtm, question))
        }),
    });
    Arc::new(SettingsViewModel::new(
        Arc::new(AppSettingsBackend::new(Arc::clone(&app.settings))),
        Arc::new(host),
        Arc::new(NativeSaveDialog),
    ))
}

impl Ui {
    fn weak(&self) -> Weak<Ui> {
        self.me.borrow().clone()
    }

    /// Runs inside the event loop once it is up.
    fn start(self: &Rc<Self>) {
        NSApplication::sharedApplication(self.mtm)
            .setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        super::dock::set_keep(self.mtm, self.app.settings.snapshot().show_in_dock);
        let weak = self.weak();
        let item = StatusItem::new(
            self.mtm,
            Rc::new(move |right, x| {
                if let Some(ui) = weak.upgrade() {
                    if right {
                        ui.show_context_menu();
                    } else {
                        ui.on_status_click(x);
                    }
                }
            }),
        );
        *self.status.borrow_mut() = item;
        // AppKit installs its own reopen handler while it finishes launching,
        // which can come after this runs: install ours once that is done.
        let weak = self.weak();
        slint::Timer::single_shot(Duration::from_millis(500), move || {
            let Some(ui) = weak.upgrade() else { return };
            let again = ui.weak();
            *ui.reopen.borrow_mut() = super::reopen::install(
                ui.mtm,
                Rc::new(move || {
                    if let Some(ui) = again.upgrade()
                        && !ui.is_panel_visible()
                    {
                        tracing::info!("reopened: showing the panel");
                        ui.show_panel();
                    }
                }),
            );
        });
        self.refresh_status();
        // The M0 benchmark times process start to this line (CoreGraphics does
        // not list status-item windows on recent macOS).
        tracing::info!("status item ready");
        let weak = self.weak();
        self.tick.start(slint::TimerMode::Repeated, TICK, move || {
            if let Some(ui) = weak.upgrade() {
                ui.on_tick();
            }
        });
        if let Some(secs) = self.options.open_panel_after {
            let weak = self.weak();
            slint::Timer::single_shot(Duration::from_secs_f64(secs), move || {
                if let Some(ui) = weak.upgrade() {
                    ui.show_panel();
                }
            });
        }
        if let Some(secs) = self.options.open_settings_after {
            let weak = self.weak();
            slint::Timer::single_shot(Duration::from_secs_f64(secs), move || {
                if let Some(ui) = weak.upgrade() {
                    ui.open_settings();
                }
            });
        }
        if let Some(secs) = self.options.quit_after {
            slint::Timer::single_shot(Duration::from_secs_f64(secs), || {
                let _ = slint::quit_event_loop();
            });
        }
    }

    fn open_settings(&self) {
        let existing = self.settings_window.borrow().clone();
        let window = match existing {
            Some(w) => w,
            None => match create_settings_window(Arc::clone(&self.settings_vm)) {
                Ok(w) => {
                    crate::panel_style::apply_settings(&w);
                    w.set_has_dock(true);
                    *self.settings_window.borrow_mut() = Some(Rc::clone(&w));
                    w
                }
                Err(e) => {
                    tracing::error!(error = %e, "settings window failed");
                    return;
                }
            },
        };
        refresh(&window, &self.settings_vm);
        select_opening_tab(&window, &self.settings_vm);
        apply_theme(&window, self.app_theme());
        window.window().on_close_requested(|| {
            super::dock::hide_if_no_windows();
            slint::CloseRequestResponse::HideWindow
        });
        let _ = window.show();
        super::dock::reveal(self.mtm);
    }

    fn show_context_menu(&self) {
        let entries = context_menu(&self.app.settings.snapshot());
        let rows: Vec<MenuRow> = entries
            .iter()
            .map(|e| match e {
                MenuEntry::Item { label, .. } => MenuRow::Item(label.clone()),
                MenuEntry::Separator => MenuRow::Separator,
            })
            .collect();
        *self.menu_entries.borrow_mut() = entries;
        let weak = self.weak();
        if let Some(item) = self.status.borrow().as_ref() {
            item.show_menu(
                self.mtm,
                &rows,
                Rc::new(move |index| {
                    if let Some(ui) = weak.upgrade() {
                        ui.run_menu_index(index);
                    }
                }),
            );
        }
    }

    fn run_menu_index(&self, index: usize) {
        let action = match self.menu_entries.borrow().get(index) {
            Some(MenuEntry::Item { action, .. }) => *action,
            _ => return,
        };
        match menu_command(action) {
            MenuCommand::Show(p) => {
                self.state.borrow_mut().selected = p;
                self.app.settings.set_selected_provider(p);
                self.show_panel();
            }
            MenuCommand::OpenSettings => self.open_settings(),
            MenuCommand::CheckForUpdates => {
                let checker = Arc::clone(&self.updates.checker);
                self.handle
                    .spawn(async move { checker.check_manually().await });
            }
            MenuCommand::Quit => self.confirm_and_quit(),
        }
    }

    /// "Are you sure you want to quit?", then quit: the tray menu and the
    /// panel's power icon share this.
    fn confirm_and_quit(&self) {
        if super::confirm_mac::confirm(self.mtm, &tokenmon_core::confirm::quit_question()) {
            self.quit();
        }
    }

    fn quit(&self) {
        record_live(
            &self.store,
            self.app.model.registry(),
            &self.app.settings.snapshot(),
            &self.app.sessions,
            Utc::now(),
            &SystemClock,
        );
        self.app.model.quit();
        let _ = slint::quit_event_loop();
    }

    fn on_tick(&self) {
        // "Show TokenMon in the Dock" may have changed in Settings.
        super::dock::set_keep(self.mtm, self.app.settings.snapshot().show_in_dock);
        self.refresh_status();
        if self.is_panel_visible() {
            self.render(false);
        }
    }

    /// The menu bar chrome: forced by `--chrome`, else the button's appearance.
    fn chrome(&self) -> Chrome {
        self.options.force_chrome.unwrap_or_else(|| {
            let dark = self
                .status
                .borrow()
                .as_ref()
                .is_some_and(|s| s.is_dark(self.mtm));
            if dark { Chrome::Dark } else { Chrome::Light }
        })
    }

    fn app_theme(&self) -> AppTheme {
        // The panel is a normal window: it follows the app (system) appearance,
        // which can differ from the wallpaper-tinted menu bar.
        let app = NSApplication::sharedApplication(self.mtm);
        if super::status_item::appearance_is_dark(&app.effectiveAppearance()) {
            AppTheme::Dark
        } else {
            AppTheme::Light
        }
    }

    fn segments(&self) -> (StatusMode, Vec<BarSegment>) {
        let settings = self.app.settings.snapshot();
        let used = headline_percents(self.app.model.registry(), &settings);
        let sessions = Arc::clone(&self.app.sessions);
        let content = menu_bar_content(&settings, &used, sessions.signed_in(ProviderId::Grok));
        let bars = match content {
            TrayContent::Selected {
                provider,
                used,
                shared_pool,
            } => vec![BarSegment {
                provider,
                used,
                shared_pool,
            }],
            TrayContent::Bars(bars) => bars,
            TrayContent::Empty | TrayContent::Mark => Vec::new(),
        };
        crate::status_layout::compose(
            settings.selected_provider,
            settings.show_selected_provider_in_menu_bar,
            bars,
        )
    }

    /// Re-renders the status image when what it shows changed.
    fn refresh_status(&self) {
        let (mode, segments) = self.segments();
        let chrome = self.chrome();
        let key = format!("{segments:?}-{mode:?}-{chrome:?}");
        if *self.last_status_key.borrow() == key {
            return;
        }
        let image = appkit_status::render(&segments, mode, chrome, 2).map(|r| {
            *self.status_regions.borrow_mut() = r.regions;
            r.image
        });
        if let (Some(image), Some(item)) = (image, self.status.borrow().as_ref()) {
            item.set_image(self.mtm, &image);
            *self.last_status_key.borrow_mut() = key;
        }
    }

    fn handler(&self) -> PanelHandler {
        let weak = self.weak();
        Rc::new(move |event| {
            if let Some(ui) = weak.upgrade() {
                ui.on_event(&event);
            }
        })
    }

    fn on_event(&self, event: &PanelEvent) {
        let actions = {
            let (rows, cards) = (self.rows.borrow(), self.cards.borrow());
            self.state.borrow_mut().handle(event, &rows, &cards)
        };
        for action in actions {
            match action {
                Action::Redraw => self.render(false),
                Action::Show(p) => {
                    self.state.borrow_mut().selected = p;
                    self.app.settings.set_selected_provider(p);
                    self.render(false);
                }
                Action::OpenSettings => {
                    self.hide_panel();
                    self.open_settings();
                }
                Action::Quit => {
                    self.hide_panel();
                    self.confirm_and_quit();
                }
                Action::SignIn(p) => {
                    // A failure is kept with the session; the redraw shows it.
                    let _ = self.app.signin.start(p);
                    self.hide_panel();
                }
                Action::SignOut(p) => {
                    self.app.signin.sign_out(p);
                    self.render(false);
                }
                Action::ToggleSection(section) => {
                    let expanded = self.app.settings.snapshot().is_expanded(section);
                    self.app.settings.set_expanded(!expanded, section);
                    self.render(false);
                }
                Action::SubmitApiKey(key) => {
                    let accepted =
                        commit_api_key(&mut self.state.borrow_mut(), &self.app.sessions, &key);
                    if accepted {
                        self.app.model.sign_in_completed(ProviderId::OpenRouter);
                    }
                    self.render(false);
                }
                Action::OpenUrl(url) => {
                    self.hide_panel();
                    self.updates.open_url(url);
                }
                Action::Update => self.install_update(),
                Action::OpenLeaderboard => {
                    self.hide_panel();
                    self.app.open_leaderboard(|url| self.updates.open_url(url));
                }
            }
        }
    }

    fn panel_window(&self) -> Option<Rc<PanelWindow>> {
        if let Some(p) = self.panel.borrow().clone() {
            return Some(p);
        }
        let window = match PanelWindow::create(&self.handler()) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                tracing::error!(error = %e, "panel window failed");
                return None;
            }
        };
        let (focus_ui, esc_ui, resize_ui) = (self.weak(), self.weak(), self.weak());
        window.watch(
            Rc::new(move |focused| {
                if let Some(ui) = focus_ui.upgrade() {
                    ui.on_focus(focused);
                }
            }),
            Rc::new(move || {
                if let Some(ui) = esc_ui.upgrade() {
                    ui.hide_panel();
                }
            }),
            // A native window keeps its bottom-left corner when it is resized,
            // so a shorter or taller panel must be pinned under the menu bar
            // again.
            Rc::new(move || {
                if let Some(ui) = resize_ui.upgrade()
                    && let Some(w) = ui.panel.borrow().clone().filter(|w| w.is_visible())
                {
                    ui.place(&w);
                }
            }),
        );
        *self.panel.borrow_mut() = Some(Rc::clone(&window));
        Some(window)
    }

    fn on_focus(&self, focused: bool) {
        tracing::debug!(focused, "panel focus changed");
        if focused {
            self.was_focused.set(true);
            return;
        }
        if !self.was_focused.replace(false) {
            return;
        }
        self.focus_lost_at.set(Some(Instant::now()));
        if !self.options.keep_open {
            self.hide_panel();
        }
    }

    fn is_panel_visible(&self) -> bool {
        self.panel.borrow().as_ref().is_some_and(|p| p.is_visible())
    }

    /// A left click on the status item at `x` (image points): with the panel open, another provider's bar switches tabs
    /// in place and the active one (or a gap) closes it; with it closed, the
    /// click opens it on the clicked provider.
    fn on_status_click(&self, x: Option<f64>) {
        use crate::status_layout::{
            CLICK_TOLERANCE, ClickResponse, click_response, provider_snapped,
        };
        let clicked = x.and_then(|x| {
            provider_snapped(&self.status_regions.borrow(), x as f32, CLICK_TOLERANCE)
        });
        // The click on the menu bar takes focus from the panel, which hides
        // it just before this runs; that still counts as an open panel.
        let just_lost = self
            .focus_lost_at
            .get()
            .is_some_and(|t| t.elapsed() < REOPEN_GUARD);
        let open = self.is_panel_visible() || just_lost;
        let selected = self.state.borrow().selected;
        match click_response(clicked, selected, open) {
            ClickResponse::SwitchTab(p) => {
                self.select(p);
                if self.is_panel_visible() {
                    self.render(false);
                } else {
                    self.show_panel();
                }
            }
            ClickResponse::Close => self.hide_panel(),
            ClickResponse::Open(p) => {
                if let Some(p) = p {
                    self.select(p);
                }
                self.show_panel();
            }
        }
    }

    fn select(&self, provider: ProviderId) {
        self.state.borrow_mut().selected = provider;
        self.app.settings.set_selected_provider(provider);
    }

    fn hide_panel(&self) {
        if self.is_panel_visible() {
            tracing::info!("panel hidden");
        }
        self.open_anchor.set(None);
        self.pinned.set(None);
        if let Some(p) = self.panel.borrow().as_ref().filter(|p| p.is_visible()) {
            p.hide();
        }
        self.app.model.sync_menu_open(false);
    }

    /// Installs the available update; a scheduled relaunch quits this copy.
    fn install_update(&self) {
        let updates = Arc::clone(&self.updates);
        self.handle.spawn(async move {
            let relaunching =
                crate::update::update_from_panel(&updates.checker, updates.installer.as_ref())
                    .await;
            if relaunching {
                let _ = slint::invoke_from_event_loop(|| {
                    let _ = slint::quit_event_loop();
                });
            }
        });
        self.render(false);
    }

    fn show_panel(&self) {
        self.render(true);
    }

    fn render(&self, reveal: bool) {
        if reveal {
            self.open_anchor.set(None);
        }
        let provider = self.state.borrow().selected;
        let view = {
            let state = self.state.borrow();
            build_view(
                &ViewEnv {
                    model: &self.app.model,
                    sessions: &self.app.sessions,
                    overview: &self.store,
                    version: &self.version,
                    now: Utc::now(),
                    clock: &SystemClock,
                },
                &state,
                provider,
            )
        };
        let settings = self.app.settings.snapshot();
        let rows = name_pool_tabs(
            build_switcher(&settings.visible_usage_providers(), provider),
            settings.shared_pool,
        );
        let Some(window) = self.panel_window() else {
            return;
        };
        if let PanelView::Overview(vm) = &view {
            self.cards.borrow_mut().clone_from(&vm.cards);
        }
        window.set_theme(self.app_theme());
        window.apply(&view, &rows);
        let pill = UpdatePillVm::from_state(&self.updates.checker.state());
        window.set_update_pill(pill.as_ref());
        *self.rows.borrow_mut() = rows;
        if reveal || window.is_visible() {
            self.place(&window);
        }
        if reveal {
            window.show();
            let tuned = window.tune_and_focus(self.mtm);
            tracing::info!(tuned, "panel shown");
            // The native window only exists after the first show; place again
            // on the next turn (the Windows port learned this the hard way).
            let weak = self.weak();
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let Some(ui) = weak.upgrade()
                    && let Some(w) = ui.panel.borrow().clone().filter(|w| w.is_visible())
                {
                    ui.place(&w);
                    let tuned = w.tune_and_focus(ui.mtm);
                    tracing::info!(tuned, frame = ?w.frame_description(), anchor = ?ui.status.borrow().as_ref().and_then(|s| s.anchor(ui.mtm)), "panel placed");
                }
            });
            self.app.model.set_menu_open(true);
        }
    }

    fn place(&self, window: &PanelWindow) {
        let anchor = match self.open_anchor.get() {
            Some(anchor) if window.is_visible() => anchor,
            _ => {
                let status = self.status.borrow();
                let Some(live) = status.as_ref().and_then(|s| s.anchor(self.mtm)) else {
                    return;
                };
                self.open_anchor.set(Some(live));
                live
            }
        };
        let screens = NSScreen::screens(self.mtm);
        let primary_height = screens
            .firstObject()
            .map_or(1080.0, |s| s.frame().size.height);
        let visible = NSScreen::mainScreen(self.mtm).map_or_else(
            || crate::placement::AppKitRect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: primary_height,
            },
            |s| {
                let f = s.visibleFrame();
                crate::placement::AppKitRect {
                    x: f.origin.x,
                    y: f.origin.y,
                    width: f.size.width,
                    height: f.size.height,
                }
            },
        );
        let panel_width = f64::from(super::panel::PANEL_WIDTH);
        let placed = place_under(
            crate::placement::reachable_anchor(anchor, visible, panel_width),
            visible,
            primary_height,
            panel_width,
        );
        window.set_max_height(placed.max_height as f32);
        // Size and position in one native call: resizing alone keeps the
        // bottom-left corner, which would drop the top edge for a frame.
        let height = f64::from(window.logical_size().1).min(placed.max_height);
        self.pinned.set(Some((placed.x, primary_height - placed.y)));
        if !self.pin_installed.get() && window.pin_top_on_resize(Rc::clone(&self.pinned)) {
            self.pin_installed.set(true);
        }
        if !window.set_frame_top_left(placed.x, primary_height - placed.y, panel_width, height) {
            window.window().set_position(slint::LogicalPosition::new(
                placed.x as f32,
                placed.y as f32,
            ));
        }
    }
}
