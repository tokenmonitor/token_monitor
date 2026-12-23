//! A standalone message dialog (heading, message, one or two buttons) for
//! hosts without a native message box. The caller passes translated text; the
//! dialog runs its own event loop and returns which button was pressed.

use std::cell::Cell;
use std::rc::Rc;

use slint::ComponentHandle;

/// The Slint dialog window component.
pub use generated::DialogWindow;
pub(crate) use generated::JoinWindow;

mod generated {
    #![allow(missing_docs, clippy::all, clippy::pedantic, clippy::restriction)]
    include!(concat!(env!("OUT_DIR"), "/dialog.rs"));
}

/// What to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogSpec {
    /// Window title.
    pub heading: String,
    /// The message.
    pub message: String,
    /// Text of the primary (default) button.
    pub primary: String,
    /// Text of the secondary button; empty shows only the primary one.
    pub secondary: String,
    /// Draw with the dark palette.
    pub dark: bool,
}

/// Shows the dialog and blocks until a button is pressed or the window is
/// closed. `true` means the primary button.
///
/// # Errors
/// The windowing backend could not start.
pub fn run(spec: &DialogSpec) -> Result<bool, slint::PlatformError> {
    let window = build(spec)?;
    let answer = Rc::new(Cell::new(false));
    let yes = Rc::clone(&answer);
    window.on_primary_clicked(move || {
        yes.set(true);
        let _ = slint::quit_event_loop();
    });
    window.on_secondary_clicked(|| {
        let _ = slint::quit_event_loop();
    });
    window.window().on_close_requested(|| {
        let _ = slint::quit_event_loop();
        slint::CloseRequestResponse::HideWindow
    });
    window.show()?;
    slint::run_event_loop()?;
    Ok(answer.get())
}

/// Creates the window with `spec` applied, without showing it.
///
/// # Errors
/// The windowing backend could not start.
pub fn build(spec: &DialogSpec) -> Result<DialogWindow, slint::PlatformError> {
    let window = DialogWindow::new()?;
    window.set_heading(spec.heading.as_str().into());
    window.set_message(spec.message.as_str().into());
    window.set_primary(spec.primary.as_str().into());
    window.set_secondary(spec.secondary.as_str().into());
    window.set_dark(spec.dark);
    Ok(window)
}

/// Ask from a background task without nesting or quitting the app event loop.
/// Closing, timeout, and backend errors never authorize a change.
pub fn ask_async(message: String, done: impl FnOnce(bool) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        let Ok(window) = build(&DialogSpec {
            heading: "TokenMon".into(),
            message,
            primary: tokenmon_core::confirm::yes(),
            secondary: tokenmon_core::confirm::cancel(),
            dark: false,
        }) else {
            return;
        };
        let answer = Rc::new(Cell::new(Some(done)));
        let weak = window.as_weak();
        let finish = Rc::new(move |ok| {
            if let Some(done) = answer.take() {
                done(ok);
                if let Some(window) = weak.upgrade() {
                    let _ = window.hide();
                }
            }
        });
        let yes = finish.clone();
        window.on_primary_clicked(move || yes(true));
        let no = finish.clone();
        window.on_secondary_clicked(move || no(false));
        let closed = finish.clone();
        window.window().on_close_requested(move || {
            closed(false);
            slint::CloseRequestResponse::HideWindow
        });
        if window.show().is_ok() {
            slint::Timer::single_shot(std::time::Duration::from_secs(60), move || finish(false));
        }
    });
}
