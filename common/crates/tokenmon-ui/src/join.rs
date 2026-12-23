//! The sheet that joins the leaderboard, and the pixel character it shares with
//! the website. The caller does the joining; this module only shows the form
//! and its result.

use std::cell::RefCell;

use slint::{ComponentHandle, ModelRc, VecModel};

pub use crate::dialog::JoinWindow;

/// What the user chose on the sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinChoice {
    /// The public name, possibly empty.
    pub nickname: String,
    /// Report from today (UTC) rather than from tomorrow.
    pub include_today: bool,
    /// Publish how usage splits across models.
    pub show_mix: bool,
}

/// How a join ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinOutcome {
    /// Sharing is on and the profile was accepted.
    Joined,
    /// Sharing is on, but the profile was not accepted.
    ProfileFailed,
    /// The nickname has characters the leaderboard does not take.
    BadNickname,
    /// The key could not be stored, so nothing is shared.
    KeyFailed,
}

/// Reports the outcome of a join back to the sheet, from any thread.
pub type JoinReply = Box<dyn FnOnce(JoinOutcome) + Send>;

/// The pixel character of a public ID: its colour and its 5 by 5 cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identicon {
    /// Red, green and blue of the filled cells.
    pub rgb: (u8, u8, u8),
    /// Cells row by row; `true` is filled. Each row reads the same backwards.
    pub cells: [bool; 25],
}

/// The first sixteen characters of a public ID, which the website shows.
#[must_use]
pub fn short_id(id: &str) -> &str {
    id.get(..16).unwrap_or(id)
}

impl Identicon {
    /// The character of `id`, a hex public ID, as tokenmon.xyz draws it.
    ///
    /// ```
    /// use tokenmon_ui::join::Identicon;
    /// let icon = Identicon::of("c8f395b38dc8acfe");
    /// assert_eq!(icon.cells[0], icon.cells[4]);
    /// ```
    #[must_use]
    pub fn of(id: &str) -> Self {
        let id = short_id(id);
        let digit = |i: usize| {
            id.as_bytes()
                .get(i)
                .and_then(|&c| char::from(c).to_digit(16))
                .unwrap_or(0)
        };
        let tail = id.get(id.len().saturating_sub(4)..).unwrap_or(id);
        let hue = u32::from_str_radix(tail, 16).unwrap_or(0) % 360;
        let mut cells = [false; 25];
        for (i, cell) in cells.iter_mut().enumerate() {
            let (y, x) = (i / 5, i % 5);
            *cell = digit(y * 3 + x.min(4 - x)) % 2 == 1;
        }
        Self {
            rgb: hsl(hue, 0.52, 0.47),
            cells,
        }
    }

    /// The colour for Slint.
    #[must_use]
    pub fn tint(&self) -> slint::Color {
        slint::Color::from_rgb_u8(self.rgb.0, self.rgb.1, self.rgb.2)
    }

    /// The cells for Slint.
    #[must_use]
    pub fn model(&self) -> ModelRc<bool> {
        ModelRc::new(VecModel::from(self.cells.to_vec()))
    }
}

/// CSS `hsl()` to 8-bit RGB.
fn hsl(hue: u32, saturation: f64, lightness: f64) -> (u8, u8, u8) {
    let amplitude = saturation * lightness.min(1.0 - lightness);
    let channel = |n: f64| {
        let k = (n + f64::from(hue) / 30.0) % 12.0;
        let value = lightness - amplitude * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "the value is between 0 and 255"
        )]
        let byte = (value * 255.0).round() as u8;
        byte
    };
    (channel(0.0), channel(8.0), channel(4.0))
}

thread_local! {
    /// The sheet on screen, so a second request raises it instead of stacking.
    static SHEET: RefCell<Option<JoinWindow>> = const { RefCell::new(None) };
}

/// Show the sheet for the public ID `id`, from any thread. `joined` opens it on
/// the confirmation step. `join` runs when the Join button is pressed and
/// `see_row` when "See my row" is. Returns `false` without an event loop.
pub fn open(
    id: String,
    joined: bool,
    join: impl Fn(JoinChoice, JoinReply) + Send + 'static,
    see_row: impl Fn() + Send + 'static,
) -> bool {
    slint::invoke_from_event_loop(move || {
        SHEET.with_borrow_mut(|sheet| {
            if let Some(window) = sheet.as_ref().filter(|w| w.window().is_visible()) {
                let _ = window.show();
                return;
            }
            let Ok(window) = window(&id, joined, join, see_row) else {
                return;
            };
            if window.show().is_ok() {
                *sheet = Some(window);
            }
        });
    })
    .is_ok()
}

/// Creates the wired sheet for `id` without showing it.
///
/// # Errors
/// The windowing backend could not start.
pub fn window(
    id: &str,
    joined: bool,
    join: impl Fn(JoinChoice, JoinReply) + 'static,
    see_row: impl Fn() + 'static,
) -> Result<JoinWindow, slint::PlatformError> {
    let window = JoinWindow::new()?;
    let icon = Identicon::of(id);
    window.set_cells(icon.model());
    window.set_tint(icon.tint());
    window.set_short_id(short_id(id).into());
    window.set_joined(joined);
    wire(&window, join, see_row);
    Ok(window)
}

fn wire(
    window: &JoinWindow,
    join: impl Fn(JoinChoice, JoinReply) + 'static,
    see_row: impl Fn() + 'static,
) {
    let weak = window.as_weak();
    window.on_join(move || {
        let Some(window) = weak.upgrade() else {
            return;
        };
        window.set_busy(true);
        window.set_problem("".into());
        let target = window.as_weak();
        join(
            JoinChoice {
                nickname: window.get_nickname().trim().to_owned(),
                include_today: window.get_include_today(),
                show_mix: window.get_show_mix(),
            },
            Box::new(move |outcome| {
                let _ = target.upgrade_in_event_loop(move |window| show(&window, outcome));
            }),
        );
    });
    window.on_see_row(see_row);
    let weak = window.as_weak();
    let close = move || {
        if let Some(window) = weak.upgrade() {
            let _ = window.hide();
        }
    };
    window.on_back(close.clone());
    window.on_done(close);
}

fn show(window: &JoinWindow, outcome: JoinOutcome) {
    window.set_busy(false);
    let problem = match outcome {
        JoinOutcome::Joined => String::new(),
        JoinOutcome::ProfileFailed => {
            window.set_nickname("".into());
            tokenmon_core::tr!("Leaderboard unavailable").to_string()
        }
        JoinOutcome::BadNickname => "A–Z · a–z · 0–9 · _ · -   (0–24)".to_owned(),
        JoinOutcome::KeyFailed => tokenmon_core::tr!("Key operation failed").to_string(),
    };
    window.set_problem(problem.into());
    window.set_joined(matches!(
        outcome,
        JoinOutcome::Joined | JoinOutcome::ProfileFailed
    ));
}

#[cfg(test)]
mod tests {
    use super::{Identicon, short_id};

    /// The app and the website must draw the same character for one ID.
    #[test]
    fn the_character_matches_the_website() {
        let icon = Identicon::of("c8f395b38dc8acfe");
        let cells: String = icon
            .cells
            .iter()
            .map(|&c| if c { '1' } else { '0' })
            .collect();
        assert_eq!(
            (cells.as_str(), icon.rgb),
            ("0010011111110111000100100", (182, 70, 58))
        );
        assert_eq!(Identicon::of("c8f395b38dc8acfe0123"), icon);
        assert_eq!(short_id("abc"), "abc");
    }
}
