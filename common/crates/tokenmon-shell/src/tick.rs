//! The periodic tick that keeps the tray and an open window current.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use slint::ComponentHandle;
use tokenmon_app::overview::{next_midnight, record_live};
use tokenmon_app::tray::{TrayData, context_menu, headline_percents};
use tokenmon_core::ProviderId;
use tokenmon_core::usage::Calendar;
use tokenmon_ui::settings::bind::refresh;
use tokenmon_ui::tray_icon::MenuEntry;

use crate::ui::{LOCAL_CLOCK, Ui, now_and_clock};

/// How often the tick runs.
pub const TICK: Duration = Duration::from_secs(2);

/// What the tick remembers between runs.
pub struct Ticker {
    menu: Vec<MenuEntry>,
    next_midnight: DateTime<Utc>,
}

impl Ticker {
    /// A ticker for a tray that shows `menu`, started at `now`.
    pub fn new(menu: Vec<MenuEntry>, now: DateTime<Utc>) -> Self {
        Self {
            menu,
            next_midnight: next_midnight(now, &Calendar::local(&LOCAL_CLOCK)),
        }
    }

    /// One tick: redraws the tray (usage, settings, theme and size changes all
    /// show up as a different render key, and the desktop is touched only when
    /// it changed), swaps the menu when the provider set changed, keeps an open
    /// window live, rolls the Overview over at local midnight and records the
    /// Overview history.
    pub fn tick(&mut self, ui: &Ui) {
        ui.sync_taskbar();
        let (now, clock) = now_and_clock();
        let settings = ui.app.settings.snapshot();
        let used = headline_percents(ui.app.model.registry(), &settings);
        let sessions = Arc::clone(&ui.app.sessions);
        let signed_in = move |p: ProviderId| sessions.signed_in(p);
        ui.platform().refresh_tray(
            &TrayData {
                settings: &settings,
                used_percent: &used,
                signed_in: &signed_in,
            },
            ui.anchor(),
            ui.current_theme(),
        );
        ui.sync_theme();

        let entries = context_menu(&settings);
        if entries != self.menu {
            ui.platform().set_tray_menu(&entries);
            self.menu = entries;
        }
        if now >= self.next_midnight {
            self.next_midnight = next_midnight(now, &Calendar::local(clock));
            ui.state.borrow_mut().reset_offsets();
        }
        // Cheap and written only when the series changed, so a poll just before
        // midnight reaches yesterday's row within one tick.
        record_live(
            &ui.store,
            ui.app.model.registry(),
            &settings,
            &ui.app.sessions,
            now,
            clock,
        );
        // A panel hidden by some other route (Alt+F4) must not keep the pollers
        // on the active cadence.
        ui.app.model.sync_menu_open(ui.is_panel_visible());
        if ui.is_panel_visible() {
            ui.render(false);
        }
        if let Some(window) = ui.settings_window.borrow().as_ref()
            && window.window().is_visible()
        {
            refresh(window, &ui.settings_vm);
        }
        ui.platform().after_tick(&|| ui.show_selected());
    }
}

impl Ui {
    /// Ticks every [`TICK`] from now on, for a tray that shows `menu`.
    pub fn start_ticking(self: &Rc<Self>, menu: Vec<MenuEntry>) {
        let mut ticker = Ticker::new(menu, Utc::now());
        let weak = Rc::downgrade(self);
        self.timer.start(slint::TimerMode::Repeated, TICK, move || {
            if let Some(ui) = weak.upgrade() {
                ticker.tick(&ui);
            }
        });
    }
}
