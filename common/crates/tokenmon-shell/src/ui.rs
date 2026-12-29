//! The state and behaviour of the panel, Settings and their actions, on the
//! Slint UI thread.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use slint::ComponentHandle;
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::winit::keyboard::{Key, NamedKey};
use tokenmon_app::app::App;
use tokenmon_app::overview::{OverviewStore, record_live};
use tokenmon_app::panel::{Action, PanelState, PanelView, ViewEnv, build_view, commit_api_key};
use tokenmon_app::panel_host::{SinglePanel, TaskbarPark, TaskbarStep, WindowFactory, select_tab};
use tokenmon_app::startup::PendingShow;
use tokenmon_app::tray::{ClickAction, MenuCommand, Rect, click_action, was_foreground};
use tokenmon_app::updates::UpdateService;
use tokenmon_core::{AppTheme, ProviderId, SystemClock, ThemeTracker};
use tokenmon_ui::panels::common::UpdatePillVm;
use tokenmon_ui::panels::events::{PanelEvent, PanelHandler};
use tokenmon_ui::panels::overview::OverviewCardVm;
use tokenmon_ui::panels::switcher::{RowVm, build_switcher, name_pool_tabs};
use tokenmon_ui::settings::SettingsViewModel;
use tokenmon_ui::settings::bind::{
    SettingsWindow, apply_theme, create_settings_window, refresh, select_opening_tab,
};

use crate::panel_window::PanelWindow;
use crate::platform::ShellPlatform;

/// A "show the panel" request from a second launch, which may precede the UI.
pub static SHOW_REQUEST: PendingShow = PendingShow::new();

/// The OS clock: local offsets follow the zone's DST rules per instant.
pub static LOCAL_CLOCK: SystemClock = SystemClock;

/// The instant now, with the clock that reads its local offset.
pub fn now_and_clock() -> (DateTime<Utc>, &'static SystemClock) {
    (Utc::now(), &LOCAL_CLOCK)
}

/// What a native panel window reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSignal {
    /// Keyboard focus was gained (`true`) or lost.
    Focused(bool),
    /// The system theme may have changed.
    ThemeChanged,
    /// The window took a new size or scale factor.
    Resized,
    /// Escape was pressed.
    Escape,
}

/// What an app hands the shell to build its [`Ui`].
pub struct UiParts {
    /// The running app.
    pub app: Rc<App>,
    /// The Overview history.
    pub store: Arc<OverviewStore>,
    /// This build's version.
    pub version: String,
    /// The update checker and installer.
    pub updates: Arc<UpdateService>,
    /// The runtime that runs background work.
    pub handle: tokio::runtime::Handle,
    /// The Settings window's view model.
    pub settings_vm: Arc<SettingsViewModel>,
    /// What this desktop decides.
    pub platform: Rc<dyn ShellPlatform>,
    /// `--debug-panel`: log focus changes.
    pub debug_panel: bool,
}

/// What the UI thread owns. `Rc` state is not `Send`, so background callbacks
/// never capture it: they post a closure that reaches it through [`with_ui`].
pub struct Ui {
    /// The one panel window; every tab is a body inside it (#81).
    panel: SinglePanel<PanelWindow>,
    /// What the panels remember between redraws.
    pub state: RefCell<PanelState>,
    rows: RefCell<Vec<RowVm>>,
    cards: RefCell<Vec<OverviewCardVm>>,
    last_view: RefCell<Option<PanelView>>,
    /// The "Update available" pill last applied to the panel window.
    last_pill: RefCell<Option<UpdatePillVm>>,
    /// Where the tray icon was last seen; the panel opens next to it.
    anchor: Cell<Option<Rect>>,
    /// Whether the user dragged the panel away from the tray icon: it then
    /// stays where it was left for as long as the app runs.
    moved: Rc<Cell<bool>>,
    /// "Show TokenMon in the taskbar": the panel minimized in place of hidden.
    park: TaskbarPark,
    /// Whether the panel has keyboard focus, and when it last lost it (to tell
    /// "was in front" at a tray press; see [`was_foreground`]).
    focused: Cell<bool>,
    focus_lost_at: Cell<Option<Instant>>,
    /// The decision taken when the button went down on the tray icon.
    pending_click: Cell<Option<ClickAction>>,
    platform: Rc<dyn ShellPlatform>,
    /// The Overview history.
    pub store: Arc<OverviewStore>,
    /// The running app.
    pub app: Rc<App>,
    version: String,
    updates: Arc<UpdateService>,
    handle: tokio::runtime::Handle,
    /// The Settings window's view model.
    pub settings_vm: Arc<SettingsViewModel>,
    /// The Settings window, once opened.
    pub settings_window: RefCell<Option<Rc<SettingsWindow>>>,
    /// The app theme last applied to the windows.
    theme: RefCell<ThemeTracker>,
    /// Drives the periodic tick.
    pub(crate) timer: slint::Timer,
    debug_panel: bool,
    me: Weak<Ui>,
}

thread_local! {
    static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

/// Runs `f` on the UI thread with the UI state, if it is set up.
pub fn with_ui(f: impl FnOnce(&Rc<Ui>) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(ui) = current() {
            f(&ui);
        }
    });
}

/// The UI state of this thread, for a callback that cannot wait for the event
/// loop.
pub fn current() -> Option<Rc<Ui>> {
    UI.with(|u| u.borrow().clone())
}

impl Ui {
    /// Builds the UI state and makes it the one [`with_ui`] reaches.
    pub fn install(parts: UiParts) -> Rc<Self> {
        let selected = parts.app.settings.snapshot().selected_provider;
        let ui = Rc::new_cyclic(|me: &Weak<Self>| Self {
            panel: SinglePanel::new(panel_factory(me.clone())),
            state: RefCell::new(PanelState::new(selected)),
            rows: RefCell::new(Vec::new()),
            cards: RefCell::new(Vec::new()),
            last_view: RefCell::new(None),
            last_pill: RefCell::new(None),
            anchor: Cell::new(None),
            moved: Rc::default(),
            park: TaskbarPark::default(),
            focused: Cell::new(false),
            focus_lost_at: Cell::new(None),
            pending_click: Cell::new(None),
            platform: parts.platform,
            store: parts.store,
            app: parts.app,
            version: parts.version,
            updates: parts.updates,
            handle: parts.handle,
            settings_vm: parts.settings_vm,
            settings_window: RefCell::new(None),
            theme: RefCell::new(ThemeTracker::new()),
            timer: slint::Timer::default(),
            debug_panel: parts.debug_panel,
            me: me.clone(),
        });
        UI.with(|u| *u.borrow_mut() = Some(Rc::clone(&ui)));
        ui
    }

    /// Lets go of the UI state, so that dropping the last handle ends it.
    pub fn uninstall() {
        UI.with(|u| u.borrow_mut().take());
    }

    /// The handler every panel window routes its actions to.
    fn handler(&self) -> PanelHandler {
        let weak = self.me.clone();
        Rc::new(move |event| {
            if let Some(ui) = weak.upgrade() {
                ui.on_event(&event);
            }
        })
    }

    /// The panel window, created and wired on first use. There is never a
    /// second one: tabs switch inside it.
    fn panel_window(&self) -> Option<Rc<PanelWindow>> {
        match self.panel.get_or_create() {
            Ok(w) => Some(w),
            Err(e) => {
                tracing::error!(error = %e, "panel window failed");
                None
            }
        }
    }

    /// The panel window, if it has been created.
    pub fn existing_panel(&self) -> Option<Rc<PanelWindow>> {
        self.panel.existing()
    }

    /// Passes the native window's events to [`on_window_signal`](Self::on_window_signal).
    fn wire_window_events(&self, window: &PanelWindow) {
        use slint::winit_030::{EventResult, WinitWindowAccessor};
        let weak = self.me.clone();
        window.window().on_winit_window_event(move |_, event| {
            if let (Some(signal), Some(ui)) = (window_signal(event), weak.upgrade()) {
                ui.on_window_signal(signal);
            }
            EventResult::Propagate
        });
    }

    /// Escape closes the panel and focus changes are tracked for the tray
    /// click toggle. Losing focus does NOT close it: the panel stays open
    /// until the user closes it (maintainer decision on #81).
    pub fn on_window_signal(&self, signal: WindowSignal) {
        match signal {
            WindowSignal::Focused(focused) => {
                self.note_focus(focused);
                // A click on the taskbar button restored the parked panel.
                let now = Instant::now();
                if focused
                    && self
                        .panel
                        .existing()
                        .is_some_and(|w| self.park.take_restore(&*w, now))
                {
                    self.app.model.set_menu_open(true);
                    self.replace_soon();
                }
            }
            WindowSignal::ThemeChanged => self.sync_theme(),
            // The window took its real size (first show, new content, a scale
            // change): place it again. Deferred so placement never runs inside
            // a winit callback.
            WindowSignal::Resized => self.replace_soon(),
            WindowSignal::Escape => self.hide_all(),
        }
    }

    /// The effective app theme: the user's choice, resolved against the
    /// desktop's dark/light setting when it is "System".
    fn effective_theme(&self) -> AppTheme {
        self.app
            .settings
            .snapshot()
            .theme_preference
            .resolve(self.platform.system_theme())
    }

    /// The theme new windows start with: the last one applied, else the effective one.
    pub fn current_theme(&self) -> AppTheme {
        let known = self.theme.borrow().current();
        known.unwrap_or_else(|| {
            let now = self.effective_theme();
            self.theme.borrow_mut().update(now);
            now
        })
    }

    /// Re-reads the app theme and, when it changed, restyles the panel,
    /// Settings and what the desktop draws. Runs on the tick and on
    /// theme-change events.
    pub fn sync_theme(&self) {
        let next = self.effective_theme();
        let Some(now) = self.theme.borrow_mut().update(next) else {
            return;
        };
        if let Some(panel) = self.panel.existing() {
            panel.set_theme(now);
        }
        let settings = self.settings_window.borrow();
        if let Some(settings) = settings.as_ref() {
            apply_theme(settings, now);
        }
        self.platform
            .theme_changed(now, settings.as_ref().map(|s| s.window()));
    }

    /// Records a focus change of the panel.
    fn note_focus(&self, focused: bool) {
        self.focused.set(focused);
        if self.debug_panel {
            tracing::info!(focused, "panel: focus changed");
        }
        if !focused {
            self.focus_lost_at.set(Some(Instant::now()));
        }
    }

    /// Whether the panel was the foreground window at this instant (see
    /// [`was_foreground`]).
    fn panel_was_foreground(&self) -> bool {
        was_foreground(
            self.focused.get(),
            self.focus_lost_at.get().map(|t| t.elapsed()),
        )
    }

    /// Records where the tray icon is.
    pub fn set_anchor(&self, anchor: Rect) {
        self.anchor.set(Some(anchor));
    }

    /// What this desktop decides.
    pub(crate) fn platform(&self) -> &dyn ShellPlatform {
        self.platform.as_ref()
    }

    /// Where the tray icon was last seen.
    pub fn anchor(&self) -> Option<Rect> {
        self.anchor.get()
    }

    /// The button went down on the tray icon. The press may already have moved
    /// focus away, so what the click does is decided now, from whether the
    /// panel was in front just before it.
    pub fn tray_press(&self) -> ClickAction {
        let action = click_action(self.is_panel_visible(), self.panel_was_foreground());
        self.pending_click.set(Some(action));
        action
    }

    /// The button came up: opens, raises or closes the panel.
    pub fn tray_release(&self) {
        let action = self
            .pending_click
            .take()
            .unwrap_or_else(|| click_action(self.is_panel_visible(), self.panel_was_foreground()));
        match action {
            ClickAction::Show => self.show_selected(),
            ClickAction::BringToFront => self.raise_panel(),
            ClickAction::Hide => self.hide_all(),
        }
    }

    /// Brings the visible panel to the front with keyboard focus.
    fn raise_panel(&self) {
        if let Some(window) = self.panel.existing()
            && self.platform.raise(&window)
        {
            self.replace_soon();
        }
    }

    /// Switches to `provider`'s tab and shows the panel.
    pub fn show_tab(&self, provider: ProviderId) {
        select_tab(&mut self.state.borrow_mut(), provider, &|p| {
            self.app.settings.set_selected_provider(p);
        });
        self.render(true);
    }

    /// Shows the panel on the selected tab.
    pub fn show_selected(&self) {
        let provider = self.state.borrow().selected;
        self.show_tab(provider);
    }

    /// Builds the selected provider's view and applies it; with `reveal` the
    /// window is placed near the tray and shown. Without it, nothing happens
    /// unless the view changed.
    pub fn render(&self, reveal: bool) {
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
        let settings = self.app.settings.snapshot();
        let rows = name_pool_tabs(
            build_switcher(&settings.visible_usage_providers(), provider),
            settings.shared_pool,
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
        if !reveal && window.is_visible() && !self.park.is_parked() {
            // New content can change the panel's height: fit it again, so it
            // never grows down into the taskbar.
            self.place(&window);
        }
        if reveal {
            self.park.unpark(&*window);
            self.place(&window);
            window.show();
            self.platform.after_show(&window, self.in_taskbar());
            debug_assert_eq!(self.panel.creations(), 1, "one panel window only");
            // On the first show the native window only now exists, and the
            // position set before it can be dropped: place it again.
            self.replace_soon();
            self.app.model.set_menu_open(true);
        }
    }

    /// Re-places the panel on the next event-loop turn, if it is still on
    /// screen then.
    fn replace_soon(&self) {
        let weak = self.me.clone();
        slint::Timer::single_shot(Duration::ZERO, move || {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            if let Some(window) = ui
                .panel
                .existing()
                .filter(|w| w.is_visible() && !ui.park.is_parked())
            {
                ui.place(&window);
            }
        });
    }

    fn place(&self, window: &PanelWindow) {
        // A minimized window reports an off-screen position; it is placed
        // again once it is restored.
        if window.is_minimized() {
            return;
        }
        self.platform
            .place(window, self.anchor.get(), self.moved.get());
    }

    /// Whether the panel is open on screen (not hidden, not minimized to the
    /// taskbar).
    pub fn is_panel_visible(&self) -> bool {
        self.panel.existing().is_some_and(|w| w.is_visible()) && !self.park.is_parked()
    }

    /// "Show TokenMon in the taskbar".
    fn in_taskbar(&self) -> bool {
        self.app.settings.snapshot().show_in_dock
    }

    /// Closes the panel: minimized to the taskbar while the setting is on,
    /// hidden otherwise.
    pub fn hide_all(&self) {
        if let Some(w) = self.panel.existing() {
            self.park.close(self.in_taskbar(), &*w);
        }
        self.focused.set(false);
        // Also when nothing is visible: a window closed another way (Alt+F4)
        // must not leave the pollers on the active cadence.
        self.app.model.sync_menu_open(false);
    }

    /// Brings the panel in line with "Show TokenMon in the taskbar": at start
    /// and on every tick.
    pub fn sync_taskbar(&self) {
        let window = self.panel.existing();
        match self
            .park
            .sync(self.in_taskbar(), window.as_deref().map(|w| w as _))
        {
            TaskbarStep::Park => {
                self.render(false);
                let Some(w) = self.panel_window() else { return };
                self.place(&w);
                self.platform.set_taskbar_button(&w, true);
                self.park.park(&*w, Instant::now());
                self.app.model.sync_menu_open(false);
            }
            TaskbarStep::Restyle(on) => {
                if let Some(w) = window
                    && self.platform.restyle_taskbar(&w, on)
                {
                    self.raise_panel();
                }
            }
            TaskbarStep::Nothing | TaskbarStep::Unpark => {}
        }
    }

    /// Acts on a "show" request from a second launch.
    pub fn show_pending(&self) {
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

    /// Carries out what a panel asked for.
    pub fn perform(&self, action: Action) {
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
            Action::Update => self.updates.checker.open_download_page(),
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
        self.platform.prepare_settings(&window);
        refresh(&window, &self.settings_vm);
        select_opening_tab(&window, &self.settings_vm);
        let theme = self.current_theme();
        apply_theme(&window, theme);
        let _ = window.show();
        // The native window exists only once shown.
        self.platform.theme_changed(theme, Some(window.window()));
    }

    /// Carries out a tray menu command.
    pub fn run_command(&self, command: MenuCommand) {
        match command {
            MenuCommand::Show(p) => self.show_tab(p),
            MenuCommand::OpenSettings => self.open_settings(),
            MenuCommand::CheckForUpdates => {
                let checker = Arc::clone(&self.updates.checker);
                self.handle
                    .spawn(async move { checker.check_manually().await });
            }
            MenuCommand::Quit => {
                if self
                    .platform
                    .confirm(&tokenmon_core::confirm::quit_question())
                {
                    self.quit();
                }
            }
        }
    }

    /// Records the history once more, stops the pollers and ends the event loop.
    pub fn quit(&self) {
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
}

/// What the shell makes of a native window event.
pub fn window_signal(event: &WindowEvent) -> Option<WindowSignal> {
    match event {
        WindowEvent::Focused(focused) => Some(WindowSignal::Focused(*focused)),
        WindowEvent::ThemeChanged(_) => Some(WindowSignal::ThemeChanged),
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            Some(WindowSignal::Resized)
        }
        WindowEvent::KeyboardInput { event, .. }
            if event.state.is_pressed() && event.logical_key == Key::Named(NamedKey::Escape) =>
        {
            Some(WindowSignal::Escape)
        }
        _ => None,
    }
}

/// The seam that builds the one panel window: wires its actions and keys to
/// the UI the first time the shell needs it.
fn panel_factory(me: Weak<Ui>) -> WindowFactory<PanelWindow> {
    Box::new(move || {
        let ui = me.upgrade().ok_or("the UI is gone")?;
        let closer = me.clone();
        let on_close: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(ui) = closer.upgrade() {
                ui.hide_all();
            }
        });
        let window = PanelWindow::create(&ui.handler(), &on_close, Rc::clone(&ui.moved))
            .map_err(|e| e.to_string())?;
        ui.wire_window_events(&window);
        window.set_theme(ui.current_theme());
        Ok(Rc::new(window))
    })
}
