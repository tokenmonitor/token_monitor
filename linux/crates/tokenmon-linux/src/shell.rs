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
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use slint::ComponentHandle;
use tokenmon_app::app::{App, AppInputs};
use tokenmon_app::overview::{OverviewStore, next_midnight, record_live};
use tokenmon_app::panel::{Action, PanelState, PanelView, ViewEnv, build_view, commit_api_key};
use tokenmon_app::panel_host::{
    HideStep, SinglePanel, TaskbarStep, hide_step, select_tab, taskbar_step,
};
use tokenmon_app::placement::{
    PlacementInput, keep_moved_panel, max_panel_height_dip, place_panel,
};
use tokenmon_app::settings_host::{AppHost, AppSettingsBackend, HostParts};
use tokenmon_app::startup::{PendingShow, StartupFailure};
use tokenmon_app::tray::{
    ClickAction, MenuCommand, Rect, TrayController, TrayData, click_action, context_menu,
    menu_command, was_foreground,
};
use tokenmon_app::updates::UpdateService;
use tokenmon_core::polling::TokioSleeper;
use tokenmon_core::usage::Calendar;
use tokenmon_core::{AppTheme, Clock, ProviderId, SystemClock, ThemeTracker};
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
use tokenmon_ui::panels::common::UpdatePillVm;
use tokenmon_ui::panels::events::{PanelEvent, PanelHandler};
use tokenmon_ui::panels::overview::OverviewCardVm;
use tokenmon_ui::panels::switcher::{RowVm, build_switcher};
use tokenmon_ui::settings::bind::{
    SettingsWindow, apply_theme, create_settings_window, refresh, select_opening_tab,
};
use tokenmon_ui::settings::{NativeSaveDialog, SettingsViewModel};
use tokenmon_ui::tray_icon::TaskbarTheme;

use crate::anchor::{anchor_from_click, fallback_anchor, panel_always_dark, panel_side_for};
use crate::services::{HttpsOpener, NoDesktopVerb, PRIVACY_NOTE, VAULT_UNAVAILABLE, xdg_open};
use crate::tray_model::{panel_theme, rows};
use crate::updater::{
    DetachedRelauncher, LinuxUpdateInstaller, ProcessScriptRunner, linux_release_source,
};

mod panels;
mod tray;

use panels::PanelWindow;
use tray::{HostState, HostWatch, LinuxTray, TrayCallbacks};

/// How often the UI tick runs (tray state, live panel, rollover).
const TICK: Duration = Duration::from_secs(2);

/// How long to wait for a tray host before concluding the desktop has none
/// and opening the panel as a normal window so the app is never invisible.
const TRAY_HOST_PATIENCE: Duration = Duration::from_secs(12);

/// Longest the exit waits for blocking scans (transcripts, SQLite) to end.
const RUNTIME_SHUTDOWN: Duration = Duration::from_secs(2);

/// A "show the panel" request from the socket that may precede the UI.
static SHOW_REQUEST: PendingShow = PendingShow::new();

/// Focus changes this soon after parking the panel come from parking it.
const PARK_SETTLE: Duration = Duration::from_millis(400);

/// What the UI thread owns. `Rc` state is not `Send`, so background callbacks
/// never capture it: they post a closure that reaches it through [`with_ui`].
struct Ui {
    /// The one panel window; every tab is a body inside it (#81).
    panel: SinglePanel<PanelWindow>,
    state: RefCell<PanelState>,
    rows: RefCell<Vec<RowVm>>,
    cards: RefCell<Vec<OverviewCardVm>>,
    last_view: RefCell<Option<PanelView>>,
    /// The "Update available" pill last applied to the panel window.
    last_pill: RefCell<Option<UpdatePillVm>>,
    /// Where the tray was last clicked; the panel opens next to it.
    anchor: Cell<Option<Rect>>,
    moved: Rc<Cell<bool>>,
    /// Whether the panel is minimized to the taskbar in place of hidden
    /// ("Show TokenMon in the taskbar"), since when, and the setting last
    /// applied.
    parked: Cell<bool>,
    parked_at: Cell<Option<Instant>>,
    taskbar_applied: Cell<Option<bool>>,
    /// Whether the panel has keyboard focus, and when it last lost it (to tell
    /// "was in front" at a tray click; see [`was_foreground`]).
    focused: Cell<bool>,
    focus_lost_at: Cell<Option<Instant>>,
    desktop: DesktopInfo,
    store: Arc<OverviewStore>,
    app: Rc<App>,
    version: String,
    updates: Arc<UpdateService>,
    handle: tokio::runtime::Handle,
    settings_vm: Arc<SettingsViewModel>,
    settings_window: RefCell<Option<Rc<SettingsWindow>>>,
    /// The app theme last applied to the windows.
    theme: RefCell<ThemeTracker>,
    /// The desktop's dark/light setting, kept current by the theme watcher.
    system_theme: Cell<AppTheme>,
    tray: RefCell<Option<LinuxTray>>,
    host_watch: HostWatch,
    started: Instant,
    /// The no-tray notice has been handled (panel shown once).
    no_tray_handled: Cell<bool>,
    tick: slint::Timer,
    me: Rc<RefCell<Weak<Ui>>>,
}

thread_local! {
    static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

/// Runs `f` on the UI thread with the UI state, if it is set up.
fn with_ui(f: impl FnOnce(&Rc<Ui>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = UI.with(|u| u.borrow().clone()) {
            f(&ui);
        }
    });
}

/// The OS clock: local offsets follow the zone's DST rules per instant.
static LOCAL_CLOCK: SystemClock = SystemClock;

fn now_and_clock() -> (DateTime<Utc>, &'static SystemClock) {
    (Utc::now(), &LOCAL_CLOCK)
}

fn exe_path() -> std::path::PathBuf {
    std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .unwrap_or_default()
}

impl Ui {
    /// The handler every panel window routes its actions to.
    fn handler(&self) -> PanelHandler {
        let weak = self.me.borrow().clone();
        Rc::new(move |event| {
            if let Some(ui) = weak.upgrade() {
                ui.on_event(&event);
            }
        })
    }

    /// The panel window, created and wired on first use.
    fn panel_window(&self) -> Option<Rc<PanelWindow>> {
        match self.panel.get_or_create() {
            Ok(w) => Some(w),
            Err(e) => {
                tracing::error!(error = %e, "panel window failed");
                None
            }
        }
    }

    /// Escape closes the panel and focus changes are tracked for the tray
    /// click toggle. Losing focus does NOT close it (maintainer decision on #81).
    fn wire_window_events(&self, window: &PanelWindow) {
        use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
        let weak = self.me.borrow().clone();
        window.window().on_winit_window_event(move |_, event| {
            use winit::event::WindowEvent;
            use winit::keyboard::{Key, NamedKey};
            let Some(ui) = weak.upgrade() else {
                return EventResult::Propagate;
            };
            match event {
                WindowEvent::Focused(focused) => {
                    ui.note_focus(*focused);
                    // A click on the taskbar button restored the parked panel.
                    if *focused && ui.restored_from_taskbar() {
                        ui.unparked_by_user();
                    }
                }
                WindowEvent::ThemeChanged(_) => ui.sync_theme(),
                // The window took its real size (first show, new content, a
                // scale change): place it again. Deferred so placement never
                // runs inside a winit callback.
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    ui.replace_soon();
                }
                WindowEvent::KeyboardInput { event, .. }
                    if event.state.is_pressed()
                        && event.logical_key == Key::Named(NamedKey::Escape) =>
                {
                    ui.hide_all();
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }

    /// The effective app theme: the user's choice, resolved against the
    /// desktop's dark/light setting when it is "System".
    fn effective_theme(&self) -> AppTheme {
        self.app
            .settings
            .snapshot()
            .theme_preference
            .resolve(self.system_theme.get())
    }

    /// The theme new windows start with: the last one applied, else the effective one.
    fn current_theme(&self) -> AppTheme {
        let known = self.theme.borrow().current();
        known.unwrap_or_else(|| {
            let now = self.effective_theme();
            self.theme.borrow_mut().update(now);
            now
        })
    }

    /// Re-reads the app theme and, when it changed, restyles the panel,
    /// Settings and the tray glyph. Runs on the tick and on theme-change events.
    fn sync_theme(&self) {
        let next = self.effective_theme();
        let Some(now) = self.theme.borrow_mut().update(next) else {
            return;
        };
        if let Some(panel) = self.panel.existing() {
            panel.set_theme(now);
        }
        if let Some(settings) = self.settings_window.borrow().as_ref() {
            apply_theme(settings, now);
        }
        if let Some(tray) = self.tray.borrow_mut().as_mut() {
            tray.set_theme(self.tray_theme(now));
        }
    }

    /// The glyph colour for the panel the tray icon sits in.
    fn tray_theme(&self, app_theme: AppTheme) -> TaskbarTheme {
        panel_theme(app_theme.is_dark(), panel_always_dark(self.desktop.desktop))
    }

    /// Records a focus change of the panel.
    fn note_focus(&self, focused: bool) {
        self.focused.set(focused);
        if !focused {
            self.focus_lost_at.set(Some(Instant::now()));
        }
    }

    /// Whether the panel was the foreground window at this instant.
    fn panel_was_foreground(&self) -> bool {
        was_foreground(
            self.focused.get(),
            self.focus_lost_at.get().map(|t| t.elapsed()),
        )
    }

    /// A left click on the tray icon: opens, raises or closes the panel.
    fn tray_clicked(&self, x: i32, y: i32) {
        // A panel the user moved stays where it was left: the click only
        // updates the anchor used while it has not been moved.
        if let Some(anchor) = anchor_from_click(x, y) {
            self.anchor.set(Some(anchor));
        }
        match click_action(self.is_panel_visible(), self.panel_was_foreground()) {
            ClickAction::Show => self.show_selected(),
            ClickAction::BringToFront => self.raise_panel(),
            ClickAction::Hide => self.hide_all(),
        }
    }

    /// Brings the visible panel to the front with keyboard focus (hiding and
    /// showing again is the one request every window manager honours).
    fn raise_panel(&self) {
        if let Some(window) = self.panel.existing().filter(|w| w.is_visible()) {
            window.hide();
            window.show();
            self.replace_soon();
        }
    }

    /// Switches to `provider`'s tab and shows the panel.
    fn show_tab(&self, provider: ProviderId) {
        select_tab(&mut self.state.borrow_mut(), provider, &|p| {
            self.app.settings.set_selected_provider(p);
        });
        self.render(true);
    }

    /// Shows the panel on the selected tab.
    fn show_selected(&self) {
        let provider = self.state.borrow().selected;
        self.show_tab(provider);
    }

    /// Builds the selected provider's view and applies it; with `reveal` the
    /// window is placed near the tray and shown. Without it, nothing happens
    /// unless the view changed.
    fn render(&self, reveal: bool) {
        let provider = self.state.borrow().selected;
        let (now, clock) = now_and_clock();
        let view = {
            let state = self.state.borrow();
            build_view(
                &ViewEnv {
                    model: &self.app.model,
                    sessions: &self.app.sessions,
                    overview: &self.store,
                    version: &self.version,
                    now,
                    clock,
                },
                &state,
                provider,
            )
        };
        let rows = build_switcher(
            &self.app.settings.snapshot().visible_usage_providers(),
            provider,
        );
        let pill = UpdatePillVm::from_state(&self.updates.checker.state());
        // A matching view means the window already exists, so asking for it
        // here creates nothing.
        if !reveal
            && self.last_view.borrow().as_ref() == Some(&view)
            && *self.rows.borrow() == rows
            && *self.last_pill.borrow() == pill
        {
            return;
        }
        let Some(window) = self.panel_window() else {
            return;
        };
        if let PanelView::Overview(vm) = &view {
            self.cards.borrow_mut().clone_from(&vm.cards);
        }
        window.apply(&view, &rows);
        window.set_update_pill(pill.as_ref());
        *self.last_pill.borrow_mut() = pill;
        *self.rows.borrow_mut() = rows;
        *self.last_view.borrow_mut() = Some(view);
        if !reveal && window.is_visible() && !self.parked.get() {
            // New content can change the panel's height: fit it again.
            self.place(&window);
        }
        if reveal {
            if self.parked.replace(false) {
                window.set_minimized(false);
            }
            self.place(&window);
            window.show();
            // On the first show the native window only now exists, and the
            // position set before it can be dropped: place it again.
            self.replace_soon();
            self.app.model.set_menu_open(true);
        }
    }

    /// Re-places the panel on the next event-loop turn, if it is still on
    /// screen then.
    fn replace_soon(&self) {
        let weak = self.me.borrow().clone();
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if let Some(window) = ui
                .panel
                .existing()
                .filter(|w| w.is_visible() && !ui.parked.get())
            {
                ui.place(&window);
            }
        });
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

    /// Anchors the window near the tray click inside the monitor. A panel the
    /// user moved keeps its place for as long as the app runs, pulled back only
    /// as far as needed to stay whole on its monitor. Wayland compositors place
    /// windows themselves, so no position is requested there.
    fn place(&self, window: &PanelWindow) {
        // A minimized window reports an off-screen position; it is placed
        // again once it is restored.
        if window.is_minimized() {
            return;
        }
        let (monitor, scale) = Self::monitor(window);
        let dpi = (96.0 * scale).round() as u32;
        if self.moved.get() {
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
        let anchor = self
            .anchor
            .get()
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

    /// Whether the panel is open on screen (not hidden, not minimized to the
    /// taskbar).
    fn is_panel_visible(&self) -> bool {
        self.panel.existing().is_some_and(|w| w.is_visible()) && !self.parked.get()
    }

    /// "Show TokenMon in the taskbar".
    fn in_taskbar(&self) -> bool {
        self.app.settings.snapshot().show_in_dock
    }

    /// Closes the panel: minimized to the taskbar while the setting is on,
    /// hidden otherwise.
    fn hide_all(&self) {
        if let Some(w) = self.panel.existing() {
            match hide_step(self.in_taskbar(), w.is_visible(), self.parked.get()) {
                HideStep::Minimize => {
                    self.set_parked();
                    w.set_minimized(true);
                }
                HideStep::Hide => {
                    self.parked.set(false);
                    w.hide();
                }
                HideStep::Nothing => {}
            }
        }
        self.focused.set(false);
        // Also when nothing is visible: a window closed another way must not
        // leave the pollers on the active cadence.
        self.app.model.sync_menu_open(false);
    }

    fn set_parked(&self) {
        self.parked.set(true);
        self.parked_at.set(Some(Instant::now()));
    }

    /// Whether a focus gain means the user brought the parked panel back from
    /// the taskbar: it is no longer minimized (as far as the desktop says),
    /// and it is not the focus change of parking it a moment ago.
    fn restored_from_taskbar(&self) -> bool {
        self.parked.get()
            && self
                .parked_at
                .get()
                .is_none_or(|t| t.elapsed() > PARK_SETTLE)
            && self.panel.existing().is_some_and(|w| !w.is_minimized())
    }

    /// The parked panel came back from the taskbar by the user's click.
    fn unparked_by_user(&self) {
        self.parked.set(false);
        self.app.model.set_menu_open(true);
        self.render(false);
        self.replace_soon();
    }

    /// Shows the panel minimized, so TokenMon has a taskbar button while the
    /// panel is closed.
    fn park(&self) {
        self.render(false);
        let Some(window) = self.panel_window() else {
            return;
        };
        self.place(&window);
        window.show();
        self.set_parked();
        window.set_minimized(true);
        self.app.model.sync_menu_open(false);
    }

    /// Brings the panel in line with "Show TokenMon in the taskbar": at start
    /// and whenever the setting changes (checked on every tick). The Linux
    /// panel always has a taskbar button while it is shown, so only parking
    /// changes.
    fn sync_taskbar(&self) {
        let want = self.in_taskbar();
        let shown = self.panel.existing().is_some_and(|w| w.is_visible());
        let step = taskbar_step(want, self.taskbar_applied.get(), shown, self.parked.get());
        self.taskbar_applied.set(Some(want));
        match step {
            TaskbarStep::Park => self.park(),
            TaskbarStep::Unpark => {
                self.parked.set(false);
                if let Some(w) = self.panel.existing() {
                    w.hide();
                }
            }
            TaskbarStep::Nothing | TaskbarStep::Restyle(_) => {}
        }
    }

    /// Acts on a "show" request that arrived over the socket.
    fn show_pending(&self) {
        if SHOW_REQUEST.take() {
            self.show_selected();
        }
    }

    fn on_event(&self, event: &PanelEvent) {
        let actions = {
            let (rows, cards) = (self.rows.borrow(), self.cards.borrow());
            self.state.borrow_mut().handle(event, &rows, &cards)
        };
        for action in actions {
            self.perform(action);
        }
    }

    fn perform(&self, action: Action) {
        match action {
            Action::Redraw => self.render(false),
            Action::Show(p) => self.show_tab(p),
            Action::OpenSettings => {
                self.hide_all();
                self.open_settings();
            }
            Action::Quit => self.run_command(MenuCommand::Quit),
            Action::SignIn(p) => {
                // A failure is logged and kept with the session; the redraw
                // shows it in the panel.
                let _ = self.app.signin.start(p);
                self.render(false);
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
            Action::OpenUrl(url) => self.updates.open_url(url),
            Action::OpenDownloadPage => self.updates.checker.open_download_page(),
            Action::OpenLeaderboard => {
                self.app.open_leaderboard(|url| self.updates.open_url(url));
            }
            Action::SubmitApiKey(key) => {
                let accepted =
                    commit_api_key(&mut self.state.borrow_mut(), &self.app.sessions, &key);
                if accepted {
                    self.app.model.sign_in_completed(ProviderId::OpenRouter);
                }
                self.render(false);
            }
        }
    }

    fn open_settings(&self) {
        let existing = self.settings_window.borrow().clone();
        let window = match existing {
            Some(w) => w,
            None => match create_settings_window(Arc::clone(&self.settings_vm)) {
                Ok(w) => {
                    // No desktop right-click verb exists on Linux.
                    w.set_has_desktop_menu(false);
                    w.set_has_taskbar(true);
                    *self.settings_window.borrow_mut() = Some(Rc::clone(&w));
                    w
                }
                Err(e) => {
                    tracing::error!(error = %e, "settings window failed");
                    return;
                }
            },
        };
        window.set_platform_privacy_note(tokenmon_core::i18n::tr(PRIVACY_NOTE).as_ref().into());
        refresh(&window, &self.settings_vm);
        select_opening_tab(&window, &self.settings_vm);
        apply_theme(&window, self.current_theme());
        let _ = window.show();
    }

    fn run_command(&self, command: MenuCommand) {
        match command {
            MenuCommand::Show(p) => self.show_tab(p),
            MenuCommand::OpenSettings => self.open_settings(),
            MenuCommand::CheckForUpdates => {
                let checker = Arc::clone(&self.updates.checker);
                self.handle
                    .spawn(async move { checker.check_manually().await });
            }
            MenuCommand::Quit => {
                if crate::dialog::confirm(&tokenmon_core::confirm::quit_question()) {
                    self.quit();
                }
            }
        }
    }

    fn quit(&self) {
        let (now, clock) = now_and_clock();
        record_live(
            &self.store,
            self.app.model.registry(),
            &self.app.settings.snapshot(),
            &self.app.sessions,
            now,
            clock,
        );
        self.app.model.quit();
        let _ = slint::quit_event_loop();
    }

    /// The 2 s tick: re-renders the tray, swaps the menu when the provider set
    /// changed, keeps an open panel live, rolls the Overview over at local
    /// midnight, records the Overview history and decides what to do when the
    /// desktop shows no tray.
    fn on_tick(&self, controller: &mut TrayController<TrayHandleBackend>, state: &mut TickState) {
        self.sync_taskbar();
        let (now, clock) = now_and_clock();
        let settings = self.app.settings.snapshot();
        let used: Vec<_> = self
            .app
            .model
            .registry()
            .entries()
            .iter()
            .filter_map(|e| e.poller.headline_used_percent().map(|v| (e.provider, v)))
            .collect();
        let sessions = Arc::clone(&self.app.sessions);
        let signed_in = move |p: ProviderId| sessions.signed_in(p);
        controller.refresh(
            &TrayData {
                settings: &settings,
                used_percent: &used,
                signed_in: &signed_in,
            },
            tokenmon_ui::tray_icon::TrayIconSize::Px32,
            self.tray_theme(self.current_theme()),
        );
        self.sync_theme();

        let entries = context_menu(&settings);
        if entries != state.menu {
            if let Some(tray) = self.tray.borrow().as_ref() {
                tray.set_rows(rows(&entries));
            }
            state.menu = entries;
        }
        if now >= state.next_midnight {
            state.next_midnight = next_midnight(now, &Calendar::local(clock));
            self.state.borrow_mut().reset_offsets();
        }
        record_live(
            &self.store,
            self.app.model.registry(),
            &settings,
            &self.app.sessions,
            now,
            clock,
        );
        self.app.model.sync_menu_open(self.is_panel_visible());
        if self.is_panel_visible() {
            self.render(false);
        }
        if let Some(window) = self.settings_window.borrow().as_ref()
            && window.window().is_visible()
        {
            refresh(window, &self.settings_vm);
        }
        self.check_tray_host();
    }

    /// With no tray host after a grace period (GNOME without the AppIndicator
    /// extension), the app would be invisible: open the panel as a normal
    /// window once and say how to get the tray icon.
    fn check_tray_host(&self) {
        if self.no_tray_handled.get()
            || self.host_watch.get() == HostState::Online
            || self.started.elapsed() < TRAY_HOST_PATIENCE
        {
            return;
        }
        self.no_tray_handled.set(true);
        tracing::warn!(desktop = %self.desktop.desktop, "no tray host: showing the panel as a window");
        self.show_selected();
        crate::dialog::notify_no_tray(self.desktop.capabilities.tray_package());
    }
}

/// What the periodic tick remembers between runs.
struct TickState {
    menu: Vec<tokenmon_ui::tray_icon::MenuEntry>,
    next_midnight: DateTime<Utc>,
}

/// The tray controller's backend: tooltip updates go to the running tray.
type TrayHandleBackend = tray::TrayProxy;

/// The seam that builds the one panel window.
fn panel_factory(
    me: &Rc<RefCell<Weak<Ui>>>,
) -> tokenmon_app::panel_host::WindowFactory<PanelWindow> {
    let me = Rc::clone(me);
    Box::new(move || {
        let weak = me.borrow().clone();
        let ui = weak.upgrade().ok_or("the UI is gone")?;
        let closer = weak.clone();
        let on_close: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(ui) = closer.upgrade() {
                ui.hide_all();
            }
        });
        let window = PanelWindow::create(&ui.handler(), &on_close, ui.moved.clone())
            .map_err(|e| e.to_string())?;
        ui.wire_window_events(&window);
        // Alt+F4 closes it the same way as its close button: minimized to the
        // taskbar while "Show TokenMon in the taskbar" is on.
        let closer = weak.clone();
        window.window().on_close_requested(move || {
            if let Some(ui) = closer.upgrade() {
                ui.hide_all();
            }
            slint::CloseRequestResponse::KeepWindowShown
        });
        window.set_theme(ui.current_theme());
        Ok(Rc::new(window))
    })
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
    let selected = app.settings.snapshot().selected_provider;
    let me: Rc<RefCell<Weak<Ui>>> = Rc::default();
    let host_watch = HostWatch::default();
    let ui = Rc::new(Ui {
        panel: SinglePanel::new(panel_factory(&me)),
        state: RefCell::new(PanelState::new(selected)),
        rows: RefCell::new(Vec::new()),
        cards: RefCell::new(Vec::new()),
        last_view: RefCell::new(None),
        last_pill: RefCell::new(None),
        anchor: Cell::new(None),
        moved: Rc::default(),
        parked: Cell::new(false),
        parked_at: Cell::new(None),
        taskbar_applied: Cell::new(None),
        focused: Cell::new(false),
        focus_lost_at: Cell::new(None),
        desktop: detect_from_process(),
        store,
        app: Rc::clone(&app),
        version: version.to_owned(),
        updates,
        handle: runtime.handle().clone(),
        settings_vm,
        settings_window: RefCell::new(None),
        theme: RefCell::new(ThemeTracker::new()),
        system_theme: Cell::new(theme_watcher.current()),
        tray: RefCell::new(None),
        host_watch: host_watch.clone(),
        started: Instant::now(),
        no_tray_handled: Cell::new(false),
        tick: slint::Timer::default(),
        me: Rc::clone(&me),
    });
    *ui.me.borrow_mut() = Rc::downgrade(&ui);
    UI.with(|u| *u.borrow_mut() = Some(Rc::clone(&ui)));

    let on_theme: ThemeCallback = Arc::new(|theme| {
        with_ui(move |ui| {
            ui.system_theme.set(theme);
            ui.sync_theme();
        });
    });
    theme_watcher.start(&on_theme);
    let show = SHOW_REQUEST.mark_ready() || show_panel;
    if let Err(failure) = wire_tray(&ui, runtime.handle(), &host_watch, show) {
        return fail(&failure);
    }

    let result = slint::run_event_loop_until_quit();
    ui.quit();
    // Drop the UI (its timer owns the tray controller) before the process
    // ends, then stop the workers without waiting forever for a blocking scan.
    if let Some(tray) = ui.tray.borrow_mut().take() {
        tray.shutdown();
    }
    UI.with(|u| u.borrow_mut().take());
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
    runtime: &tokio::runtime::Handle,
    watch: &HostWatch,
    show_panel: bool,
) -> Result<(), StartupFailure> {
    let settings = ui.app.settings.snapshot();
    let entries = context_menu(&settings);
    let callbacks = TrayCallbacks {
        activate: Box::new(|x, y| with_ui(move |ui| ui.tray_clicked(x, y))),
        menu: Box::new(|action| {
            with_ui(move |ui| ui.run_command(menu_command(action)));
        }),
    };
    let theme = ui.tray_theme(ui.current_theme());
    let tray = tray::spawn(runtime, rows(&entries), theme, callbacks, watch)
        .map_err(|e| StartupFailure::Tray(e.to_string()))?;
    let proxy = tray.proxy();
    *ui.tray.borrow_mut() = Some(tray);

    let mut controller = TrayController::new(proxy);
    let mut state = TickState {
        menu: entries,
        next_midnight: next_midnight(Utc::now(), &Calendar::local(&LOCAL_CLOCK)),
    };
    let weak = Rc::downgrade(ui);
    ui.tick.start(slint::TimerMode::Repeated, TICK, move || {
        if let Some(ui) = weak.upgrade() {
            ui.on_tick(&mut controller, &mut state);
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
