//! The panel, Settings and their actions, over the real app assembled with
//! fakes and a platform that records what the shell asked of it.
#![allow(missing_docs, clippy::unwrap_used)]

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use slint::Window;
use tokenmon_app::app::{App, AppInputs};
use tokenmon_app::overview::OverviewStore;
use tokenmon_app::panel::Action;
use tokenmon_app::panel_host::PARK_SETTLE;
use tokenmon_app::testing::RefusingInstaller;
use tokenmon_app::tray::{
    ClickAction, MenuCommand, PRESS_FOCUS_WINDOW, Rect, TrayData, context_menu,
};
use tokenmon_app::updates::UpdateService;
use tokenmon_core::alerts::RecordingNotifier;
use tokenmon_core::settings::{AppSettings, ThemePreference};
use tokenmon_core::storage::AppPaths;
use tokenmon_core::update::{
    AppVersion, ReleaseFeedFetcher, ReleaseSource, UpdateChecker, UpdateError, UpdateSettings,
    UrlOpener,
};
use tokenmon_core::{AppTheme, BoxFuture, ProviderId, SystemClock};
use tokenmon_platform::power::FakeEventSource;
use tokenmon_platform::secrets::{FakeEncryptor, VaultBacking};
use tokenmon_platform::shell::{DesktopVerb, MemoryRegistry, RunKeyLoginItem};
use tokenmon_platform::webauth::FakeWebAuthHost;
use tokenmon_provider_opencode::db::DataDirEnv;
use tokenmon_shell::lifecycle::{follow_changes, settings_view_model};
use tokenmon_shell::panel_window::PanelWindow;
use tokenmon_shell::platform::ShellPlatform;
use tokenmon_shell::tick::{TICK, Ticker};
use tokenmon_shell::ui::{
    SHOW_REQUEST, Ui, UiParts, WindowSignal, current, window_signal, with_ui,
};
use tokenmon_ui::settings::bind::SettingsWindow;
use tokenmon_ui::tray_icon::MenuEntry;

/// A desktop that records each call and answers as the test sets it.
#[derive(Default)]
struct FakeDesktop {
    calls: RefCell<Vec<String>>,
    dark: Cell<bool>,
    place_after_raise: Cell<bool>,
    raise_after_restyle: Cell<bool>,
    yes: Cell<bool>,
    show_after_tick: Cell<bool>,
}

impl FakeDesktop {
    fn note(&self, call: impl Into<String>) {
        self.calls.borrow_mut().push(call.into());
    }

    /// The calls since the last read.
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.borrow_mut())
    }

    fn count(calls: &[String], name: &str) -> usize {
        calls.iter().filter(|c| c.starts_with(name)).count()
    }
}

impl ShellPlatform for FakeDesktop {
    fn system_theme(&self) -> AppTheme {
        if self.dark.get() {
            AppTheme::Dark
        } else {
            AppTheme::Light
        }
    }

    fn theme_changed(&self, theme: AppTheme, settings: Option<&Window>) {
        self.note(format!("theme {theme:?} settings={}", settings.is_some()));
    }

    fn place(&self, _window: &PanelWindow, anchor: Option<Rect>, moved: bool) {
        self.note(format!("place anchor={} moved={moved}", anchor.is_some()));
    }

    fn raise(&self, _window: &PanelWindow) -> bool {
        self.note("raise");
        self.place_after_raise.get()
    }

    fn after_show(&self, _window: &PanelWindow, in_taskbar: bool) {
        self.note(format!("after_show {in_taskbar}"));
    }

    fn set_taskbar_button(&self, _window: &PanelWindow, on: bool) {
        self.note(format!("taskbar_button {on}"));
    }

    fn restyle_taskbar(&self, _window: &PanelWindow, on: bool) -> bool {
        self.note(format!("restyle {on}"));
        self.raise_after_restyle.get()
    }

    fn prepare_settings(&self, _window: &SettingsWindow) {
        self.note("prepare_settings");
    }

    fn refresh_tray(&self, data: &TrayData<'_>, anchor: Option<Rect>, theme: AppTheme) {
        self.note(format!(
            "tray anchor={} {theme:?} dock={}",
            anchor.is_some(),
            data.settings.show_in_dock
        ));
    }

    fn set_tray_menu(&self, entries: &[MenuEntry]) {
        self.note(format!("menu {}", entries.len()));
    }

    fn after_tick(&self, show: &dyn Fn()) {
        self.note("after_tick");
        if self.show_after_tick.replace(false) {
            show();
        }
    }

    fn confirm(&self, question: &str) -> bool {
        self.note(format!("confirm {question}"));
        self.yes.get()
    }
}

#[derive(Default)]
struct Pages(Mutex<Vec<String>>);

impl UrlOpener for Pages {
    fn open(&self, url: &str) {
        self.0.lock().unwrap().push(url.to_owned());
    }
}

struct Checks(Arc<AppSettings>);

impl UpdateSettings for Checks {
    fn checks_for_updates(&self) -> bool {
        self.0.snapshot().checks_for_updates
    }
}

/// A release feed with nothing newer, counting how often it was read.
#[derive(Default)]
struct Feed(AtomicUsize);

impl ReleaseFeedFetcher for Feed {
    fn fetch(&self) -> BoxFuture<'_, Result<Vec<u8>, UpdateError>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(b"[]".to_vec()) })
    }
}

struct Fixture {
    ui: Rc<Ui>,
    desktop: Rc<FakeDesktop>,
    pages: Arc<Pages>,
    feed: Arc<Feed>,
    updates: Arc<UpdateService>,
    /// Where the login item and the desktop verb are written.
    registry: Arc<MemoryRegistry>,
    runtime: &'static tokio::runtime::Runtime,
    /// The apps keep the runtime entered on the UI thread.
    _enter: tokio::runtime::EnterGuard<'static>,
    _dir: tempfile::TempDir,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        Ui::uninstall();
    }
}

fn fixture() -> Fixture {
    common::headless();
    let dir = tempfile::tempdir().unwrap();
    let runtime: &tokio::runtime::Runtime =
        Box::leak(Box::new(tokio::runtime::Runtime::new().unwrap()));
    let enter = runtime.enter();
    let app = Rc::new(
        App::build(
            AppInputs {
                paths: AppPaths::new(dir.path()),
                vault: VaultBacking::EncryptedFile(Arc::new(FakeEncryptor::default())),
                web_host: Arc::new(FakeWebAuthHost::default()),
                notifier: Arc::new(RecordingNotifier::default()),
                clock: Arc::new(SystemClock),
                version: "1.0.0".to_owned(),
                home: Some(dir.path().to_path_buf()),
                claude_config_dir: None,
                opencode_env: DataDirEnv::default(),
            },
            runtime.handle().clone(),
        )
        .unwrap(),
    );
    let pages = Arc::new(Pages::default());
    let feed = Arc::new(Feed::default());
    let updates = Arc::new(UpdateService {
        checker: Arc::new(UpdateChecker::new(
            ReleaseSource::new("linux-v", "tokenmon-linux-"),
            AppVersion::parse("1.0.0"),
            Arc::new(Checks(Arc::clone(&app.settings))),
            Arc::clone(&feed) as Arc<dyn ReleaseFeedFetcher>,
            Arc::clone(&pages) as Arc<dyn UrlOpener>,
        )),
        installer: Arc::new(RefusingInstaller),
        opener: Arc::clone(&pages) as Arc<dyn UrlOpener>,
    });
    let registry = Arc::new(MemoryRegistry::new());
    let settings_vm = settings_view_model(
        &app,
        &updates,
        "1.0.0",
        runtime.handle(),
        Arc::new(RunKeyLoginItem::new(registry.clone(), "tokenmon")),
        Arc::new(DesktopVerb::new(registry.clone(), "tokenmon")),
        |_| true,
    );
    let desktop = Rc::new(FakeDesktop::default());
    let ui = Ui::install(UiParts {
        store: Arc::new(OverviewStore::open(dir.path())),
        app,
        version: "1.0.0".to_owned(),
        updates: Arc::clone(&updates),
        handle: runtime.handle().clone(),
        settings_vm,
        platform: Rc::clone(&desktop) as Rc<dyn ShellPlatform>,
        debug_panel: true,
    });
    Fixture {
        ui,
        desktop,
        pages,
        feed,
        updates,
        registry,
        runtime,
        _enter: enter,
        _dir: dir,
    }
}

fn panel(f: &Fixture) -> Rc<PanelWindow> {
    f.ui.existing_panel().unwrap()
}

#[test]
fn test_showing_opens_one_window_places_it_and_places_it_again() {
    let f = fixture();
    assert!(!f.ui.is_panel_visible());
    f.ui.show_selected();
    assert!(f.ui.is_panel_visible());
    assert!(f.ui.app.model.is_menu_open());
    let calls = f.desktop.take();
    assert_eq!(calls, ["place anchor=false moved=false", "after_show true"]);
    common::run_posted();
    assert_eq!(f.desktop.take(), ["place anchor=false moved=false"]);
    f.ui.hide_all();
    assert!(!f.ui.is_panel_visible());
    assert!(!f.ui.app.model.is_menu_open());
    // A hidden panel is not placed by work still queued for it.
    f.ui.on_window_signal(WindowSignal::Resized);
    common::run_posted();
    assert_eq!(f.desktop.take(), [""; 0]);
}

#[test]
fn test_the_anchor_reaches_placement() {
    let f = fixture();
    assert_eq!(f.ui.anchor(), None);
    let icon = Rect {
        x: 10,
        y: 20,
        width: 16,
        height: 16,
    };
    f.ui.set_anchor(icon);
    assert_eq!(f.ui.anchor(), Some(icon));
    f.ui.show_tab(ProviderId::Claude);
    assert_eq!(f.desktop.take()[0], "place anchor=true moved=false");
}

#[test]
fn test_tray_clicks_open_raise_and_close() {
    let f = fixture();
    assert_eq!(f.ui.tray_press(), ClickAction::Show);
    f.ui.tray_release();
    assert!(f.ui.is_panel_visible());
    common::run_posted();
    f.desktop.take();

    // Never focused: it is brought to the front, and placed again only when
    // the desktop asks for it.
    assert_eq!(f.ui.tray_press(), ClickAction::BringToFront);
    f.ui.tray_release();
    common::run_posted();
    assert_eq!(f.desktop.take(), ["raise"]);
    f.desktop.place_after_raise.set(true);
    f.ui.tray_release();
    common::run_posted();
    assert_eq!(FakeDesktop::count(&f.desktop.take(), "place"), 1);

    // In front, or only just out of it: the click closes it.
    f.ui.on_window_signal(WindowSignal::Focused(true));
    f.ui.on_window_signal(WindowSignal::Focused(false));
    assert_eq!(f.ui.tray_press(), ClickAction::Hide);
    f.ui.tray_release();
    assert!(!f.ui.is_panel_visible());

    // A release with no press decides on the spot.
    std::thread::sleep(PRESS_FOCUS_WINDOW);
    f.ui.tray_release();
    assert!(f.ui.is_panel_visible());
}

#[test]
fn test_escape_and_the_close_buttons_close_the_panel() {
    let f = fixture();
    f.ui.show_selected();
    f.ui.on_window_signal(WindowSignal::Escape);
    assert!(!f.ui.is_panel_visible());
    f.ui.show_selected();
    panel(&f).component().invoke_close_panel();
    assert!(!f.ui.is_panel_visible());
    f.ui.show_selected();
    panel(&f)
        .window()
        .dispatch_event(slint::platform::WindowEvent::CloseRequested);
    assert!(!f.ui.is_panel_visible());
}

#[test]
fn test_theme_follows_the_desktop_once_per_change() {
    let f = fixture();
    assert_eq!(f.ui.current_theme(), AppTheme::Light);
    f.ui.sync_theme();
    assert_eq!(f.desktop.take(), [""; 0]);
    f.desktop.dark.set(true);
    f.ui.on_window_signal(WindowSignal::ThemeChanged);
    f.ui.sync_theme();
    assert_eq!(f.desktop.take(), ["theme Dark settings=false"]);
    // With both windows open, both are restyled.
    f.ui.show_selected();
    f.ui.perform(Action::OpenSettings);
    f.desktop.take();
    f.desktop.dark.set(false);
    f.ui.sync_theme();
    assert_eq!(f.desktop.take(), ["theme Light settings=true"]);
}

#[test]
fn test_redraws_happen_only_when_something_changed() {
    let f = fixture();
    // Without a panel yet, a redraw builds it hidden.
    f.ui.render(false);
    assert!(f.ui.existing_panel().is_some());
    assert!(!f.ui.is_panel_visible());
    f.ui.show_tab(ProviderId::Claude);
    common::run_posted();
    f.desktop.take();
    f.ui.perform(Action::Redraw);
    assert_eq!(f.desktop.take(), [""; 0]);
    let section = tokenmon_core::settings::PanelSection::ClaudeModels;
    let before = f.ui.app.settings.snapshot().is_expanded(section);
    f.ui.perform(Action::ToggleSection(section));
    assert_eq!(f.ui.app.settings.snapshot().is_expanded(section), !before);
}

#[test]
fn test_panel_actions_reach_the_app() {
    let f = fixture();
    f.ui.perform(Action::Show(ProviderId::ChatGpt));
    assert_eq!(
        f.ui.app.settings.snapshot().selected_provider,
        ProviderId::ChatGpt
    );
    f.ui.perform(Action::OpenUrl("https://example.com/a"));
    f.ui.perform(Action::Update);
    f.ui.perform(Action::OpenLeaderboard);
    assert_eq!(f.pages.0.lock().unwrap().len(), 3);
    f.ui.perform(Action::SignIn(ProviderId::Claude));
    f.ui.perform(Action::SignOut(ProviderId::Claude));
    f.ui.show_tab(ProviderId::OpenRouter);
    f.ui.perform(Action::SubmitApiKey(String::new()));
    assert!(f.ui.state.borrow().key_error.is_some());
    f.ui.perform(Action::SubmitApiKey("sk-or-test".to_owned()));
    assert!(f.ui.state.borrow().key_error.is_none());
}

#[test]
fn test_a_click_in_the_panel_is_carried_out() {
    let f = fixture();
    f.ui.show_tab(ProviderId::Claude);
    panel(&f).component().invoke_select_tab(0, 0);
    assert_ne!(f.ui.state.borrow().selected, ProviderId::Claude);
}

#[test]
fn test_settings_opens_once_and_hides_the_panel() {
    let f = fixture();
    f.ui.show_selected();
    f.desktop.take();
    f.ui.perform(Action::OpenSettings);
    assert!(!f.ui.is_panel_visible());
    let first = f.ui.settings_window.borrow().clone().unwrap();
    assert_eq!(
        f.desktop.take(),
        ["prepare_settings", "theme Light settings=true"]
    );
    f.ui.run_command(MenuCommand::OpenSettings);
    let second = f.ui.settings_window.borrow().clone().unwrap();
    assert!(Rc::ptr_eq(&first, &second));
    assert_eq!(FakeDesktop::count(&f.desktop.take(), "prepare_settings"), 1);
}

#[test]
fn test_menu_commands_show_check_and_ask_before_quitting() {
    let f = fixture();
    f.ui.run_command(MenuCommand::Show(ProviderId::Cursor));
    assert!(f.ui.is_panel_visible());
    f.ui.run_command(MenuCommand::CheckForUpdates);
    f.runtime.block_on(async {
        while f.feed.0.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    f.desktop.take();
    f.ui.perform(Action::Quit);
    assert_eq!(FakeDesktop::count(&f.desktop.take(), "confirm"), 1);
    assert_eq!(common::loop_ends(), 0);
    f.desktop.yes.set(true);
    f.ui.run_command(MenuCommand::Quit);
    assert_eq!(common::loop_ends(), 1);
}

#[test]
fn test_the_taskbar_setting_parks_restores_and_restyles() {
    let f = fixture();
    f.ui.app.settings.set_show_in_dock(true);
    f.ui.sync_taskbar();
    let calls = f.desktop.take();
    assert_eq!(FakeDesktop::count(&calls, "taskbar_button true"), 1);
    assert!(!f.ui.is_panel_visible());
    assert!(!f.ui.app.model.is_menu_open());

    // The taskbar button brings it back once parking has settled.
    std::thread::sleep(PARK_SETTLE + Duration::from_millis(50));
    f.ui.on_window_signal(WindowSignal::Focused(true));
    assert!(f.ui.is_panel_visible());
    assert!(f.ui.app.model.is_menu_open());
    common::run_posted();
    f.desktop.take();

    // Turning the setting off restyles the panel on screen; the desktop says
    // whether it has to be raised again.
    f.ui.app.settings.set_show_in_dock(false);
    f.ui.sync_taskbar();
    assert_eq!(f.desktop.take(), ["restyle false"]);
    f.desktop.raise_after_restyle.set(true);
    f.ui.app.settings.set_show_in_dock(true);
    f.ui.sync_taskbar();
    assert_eq!(f.desktop.take(), ["restyle true", "raise"]);
    f.ui.sync_taskbar();
    assert_eq!(f.desktop.take(), [""; 0]);

    // Closing it now minimizes it, and revealing it restores it.
    f.ui.hide_all();
    assert!(!f.ui.is_panel_visible());
    f.ui.show_selected();
    assert!(f.ui.is_panel_visible());
}

#[test]
fn test_posted_work_and_a_second_launch_reach_the_ui() {
    let f = fixture();
    assert!(current().is_some_and(|ui| Rc::ptr_eq(&ui, &f.ui)));
    with_ui(|ui| ui.show_tab(ProviderId::Grok));
    assert!(!f.ui.is_panel_visible());
    common::run_posted();
    assert!(f.ui.is_panel_visible());
    f.ui.hide_all();
    f.ui.show_pending();
    assert!(!f.ui.is_panel_visible());
    SHOW_REQUEST.request();
    f.ui.show_pending();
    assert!(f.ui.is_panel_visible());
    f.ui.quit();
    assert_eq!(common::loop_ends(), 1);
    Ui::uninstall();
    assert!(current().is_none());
}

#[test]
fn test_every_tab_fills_the_one_window() {
    let f = fixture();
    let tabs = ProviderId::USAGE_PROVIDERS
        .into_iter()
        .chain([ProviderId::Gemini, ProviderId::Overview]);
    for provider in tabs {
        f.ui.show_tab(provider);
        assert_eq!(f.ui.state.borrow().selected, provider);
    }
    assert!(f.ui.is_panel_visible());
}

#[test]
fn test_native_window_events_become_shell_signals() {
    use slint::winit_030::winit::dpi::PhysicalSize;
    use slint::winit_030::winit::event::WindowEvent;
    use slint::winit_030::winit::window::Theme;

    assert_eq!(
        window_signal(&WindowEvent::Focused(true)),
        Some(WindowSignal::Focused(true))
    );
    assert_eq!(
        window_signal(&WindowEvent::ThemeChanged(Theme::Dark)),
        Some(WindowSignal::ThemeChanged)
    );
    assert_eq!(
        window_signal(&WindowEvent::Resized(PhysicalSize::new(1, 1))),
        Some(WindowSignal::Resized)
    );
    assert_eq!(window_signal(&WindowEvent::CloseRequested), None);
}

/// The menu the tray shows for the settings as they are.
fn menu(f: &Fixture) -> Vec<MenuEntry> {
    context_menu(&f.ui.app.settings.snapshot())
}

#[test]
fn test_a_tick_redraws_the_tray_and_keeps_the_panel_live() {
    let f = fixture();
    f.ui.app.settings.set_show_in_dock(false);
    let mut ticker = Ticker::new(menu(&f), Utc::now());
    ticker.tick(&f.ui);
    assert_eq!(
        f.desktop.take(),
        ["tray anchor=false Light dock=false", "after_tick"]
    );
    // The tray is drawn with the theme on screen, before the next one is read.
    f.ui.show_tab(ProviderId::Claude);
    f.ui.perform(Action::OpenSettings);
    f.ui.show_selected();
    common::run_posted();
    f.desktop.take();
    f.desktop.dark.set(true);
    ticker.tick(&f.ui);
    let calls = f.desktop.take();
    assert_eq!(calls[0], "tray anchor=false Light dock=false");
    assert_eq!(calls[1], "theme Dark settings=true");
    assert!(f.ui.is_panel_visible());
}

#[test]
fn test_a_tick_swaps_the_menu_only_when_it_changed() {
    let f = fixture();
    let mut ticker = Ticker::new(Vec::new(), Utc::now());
    ticker.tick(&f.ui);
    assert_eq!(FakeDesktop::count(&f.desktop.take(), "menu"), 1);
    ticker.tick(&f.ui);
    assert_eq!(FakeDesktop::count(&f.desktop.take(), "menu"), 0);
}

#[test]
fn test_a_new_day_returns_the_panels_to_the_current_period() {
    let f = fixture();
    f.ui.show_tab(ProviderId::Claude);
    panel(&f).component().invoke_close_panel();
    let claude = ProviderId::Claude;
    f.ui.state.borrow_mut().handle(
        &tokenmon_ui::panels::events::PanelEvent::PreviousPeriod(claude),
        &[],
        &[],
    );
    assert_eq!(f.ui.state.borrow().offset(claude), -1);
    let mut ticker = Ticker::new(menu(&f), Utc::now());
    ticker.tick(&f.ui);
    assert_eq!(f.ui.state.borrow().offset(claude), -1);
    let mut stale = Ticker::new(menu(&f), Utc::now() - chrono::Duration::days(2));
    stale.tick(&f.ui);
    assert_eq!(f.ui.state.borrow().offset(claude), 0);
}

#[test]
fn test_the_desktop_can_ask_for_the_panel_after_a_tick() {
    let f = fixture();
    let mut ticker = Ticker::new(menu(&f), Utc::now());
    f.desktop.show_after_tick.set(true);
    ticker.tick(&f.ui);
    assert!(f.ui.is_panel_visible());
}

#[test]
fn test_ticking_runs_on_its_own() {
    let f = fixture();
    f.ui.start_ticking(menu(&f));
    f.desktop.take();
    std::thread::sleep(TICK + Duration::from_millis(100));
    common::run_posted();
    assert_eq!(FakeDesktop::count(&f.desktop.take(), "after_tick"), 1);
}

/// Drives `runtime` and runs what its tasks post, until `done`. A runtime on
/// this thread keeps what they post here, where [`common::run_posted`] finds it.
fn wait_until(runtime: &tokio::runtime::Runtime, what: &str, mut done: impl FnMut() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(
            std::time::Instant::now() < end,
            "timed out waiting for {what}"
        );
        runtime.block_on(tokio::time::sleep(Duration::from_millis(5)));
        common::run_posted();
    }
}

#[test]
fn test_settings_reach_the_login_item_and_quit() {
    let f = fixture();
    assert_eq!(f.registry.keys(), [""; 0]);
    f.ui.settings_vm.set_launch_at_login(true);
    assert_ne!(f.registry.keys(), [""; 0]);
    f.ui.settings_vm.quit();
    assert_eq!(common::loop_ends(), 0);
    common::run_posted();
    assert_eq!(common::loop_ends(), 1);
}

#[test]
fn test_changes_made_while_running_are_followed() {
    let f = fixture();
    let local = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let events = FakeEventSource::new();
    let held = Arc::strong_count(&f.ui.app.model);
    let observers = follow_changes(&f.ui.app, &f.updates, &events, local.handle());
    // The source keeps the wake gate, which reaches the pollers.
    assert!(Arc::strong_count(&f.ui.app.model) > held);

    f.ui.app
        .settings
        .set_theme_preference(ThemePreference::Dark);
    wait_until(&local, "the theme", || {
        f.desktop
            .calls
            .borrow()
            .iter()
            .any(|c| c.starts_with("theme Dark"))
    });

    assert!(f.ui.existing_panel().is_none());
    f.ui.app.settings.set_language("es");
    wait_until(&local, "the redraw", || f.ui.existing_panel().is_some());

    // Turning the check off clears what the last check found.
    f.runtime.block_on(f.updates.checker.check_manually());
    assert!(f.updates.checker.state().status_message.is_some());
    f.ui.app.settings.set_checks_for_updates(false);
    wait_until(&local, "the update check", || {
        f.updates.checker.state().status_message.is_none()
    });
    drop(observers);
}
