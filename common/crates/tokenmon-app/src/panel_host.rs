//! The one panel window, behind a factory seam (issue #81).
//!
//! Every provider tab is a body inside a single window, so the shell asks
//! [`SinglePanel::get_or_create`] for "the" window and never builds a second
//! one. The factory is injected so portable tests can count creations without
//! a display; the Windows shell passes the real Slint window constructor.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use tokenmon_core::ProviderId;

use crate::panel::PanelState;

/// Builds the panel window; the error is logged by the caller.
pub type WindowFactory<W> = Box<dyn Fn() -> Result<Rc<W>, String>>;

/// Owns at most one panel window, created lazily on first use.
pub struct SinglePanel<W> {
    factory: WindowFactory<W>,
    window: RefCell<Option<Rc<W>>>,
    creations: Cell<usize>,
}

impl<W> SinglePanel<W> {
    /// A holder that has not created its window yet.
    pub fn new(factory: WindowFactory<W>) -> Self {
        Self {
            factory,
            window: RefCell::new(None),
            creations: Cell::new(0),
        }
    }

    /// The window if it exists already; never creates one.
    pub fn existing(&self) -> Option<Rc<W>> {
        self.window.borrow().clone()
    }

    /// The window, created by the factory on the first call. A failed
    /// creation is retried on the next call and returns the error.
    ///
    /// # Errors
    ///
    /// The factory's error text when the window cannot be built.
    pub fn get_or_create(&self) -> Result<Rc<W>, String> {
        if let Some(w) = self.existing() {
            return Ok(w);
        }
        let w = (self.factory)()?;
        self.creations.set(self.creations.get() + 1);
        *self.window.borrow_mut() = Some(Rc::clone(&w));
        Ok(w)
    }

    /// How many windows this holder has created (at most one).
    pub fn creations(&self) -> usize {
        self.creations.get()
    }
}

/// Switches the panel to `provider`: records it as the selected tab and hands
/// it to `persist` (the `selectedProvider` setting, like the Mac), without
/// touching the window. Returns whether the tab changed.
pub fn select_tab(
    state: &mut PanelState,
    provider: ProviderId,
    persist: &dyn Fn(ProviderId),
) -> bool {
    let changed = state.selected != provider;
    state.selected = provider;
    persist(provider);
    changed
}

/// What closing the panel does on Windows and Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HideStep {
    /// The panel is not on screen (or already in the taskbar): nothing to do.
    Nothing,
    /// "Show TokenMon in the taskbar" is on: minimize it, so its taskbar button
    /// stays and a click on it brings the panel back.
    Minimize,
    /// The setting is off: hide it; only the tray icon remains.
    Hide,
}

/// What closing the panel does, given the taskbar setting and whether the
/// panel is on screen or already minimized to the taskbar ("parked").
///
/// ```
/// use tokenmon_app::panel_host::{HideStep, hide_step};
/// assert_eq!(hide_step(true, true, false), HideStep::Minimize);
/// assert_eq!(hide_step(false, true, false), HideStep::Hide);
/// assert_eq!(hide_step(true, true, true), HideStep::Nothing);
/// ```
pub fn hide_step(in_taskbar: bool, shown: bool, parked: bool) -> HideStep {
    match (shown, parked, in_taskbar) {
        (false, _, _) | (true, true, true) => HideStep::Nothing,
        (true, _, true) => HideStep::Minimize,
        (true, _, false) => HideStep::Hide,
    }
}

/// What applying "Show TokenMon in the taskbar" does on Windows and Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarStep {
    /// Already in effect.
    Nothing,
    /// Turned on while the panel is hidden (or at start): show it minimized,
    /// so TokenMon has a taskbar button from then on.
    Park,
    /// Turned off while the panel sits minimized in the taskbar: hide it.
    Unpark,
    /// Changed while the panel is open: give it a taskbar button (`true`) or
    /// take it away (`false`).
    Restyle(bool),
}

/// The step that brings the panel in line with the setting `in_taskbar`,
/// given what was applied last (`None` at start), whether the panel window is
/// shown, and whether it is minimized to the taskbar.
///
/// ```
/// use tokenmon_app::panel_host::{TaskbarStep, taskbar_step};
/// // At start with the setting on and no panel open: minimize it to the taskbar.
/// assert_eq!(taskbar_step(true, None, false, false), TaskbarStep::Park);
/// // Turned off while parked: hide it.
/// assert_eq!(taskbar_step(false, Some(true), true, true), TaskbarStep::Unpark);
/// ```
pub fn taskbar_step(
    in_taskbar: bool,
    applied: Option<bool>,
    shown: bool,
    parked: bool,
) -> TaskbarStep {
    if applied == Some(in_taskbar) {
        return TaskbarStep::Nothing;
    }
    match (in_taskbar, shown, parked) {
        (true, false, _) => TaskbarStep::Park,
        (false, true, true) => TaskbarStep::Unpark,
        (want, true, false) if applied.is_some() => TaskbarStep::Restyle(want),
        _ => TaskbarStep::Nothing,
    }
}
