//! Pure decoding of logind and NetworkManager values.

use tokenmon_platform::power::{NetworkLevel, PowerEvent};

/// logind `PrepareForSleep(start)`: `true` just before suspend, `false` after resume.
///
/// ```
/// use tokenmon_platform::power::PowerEvent;
/// use tokenmon_platform_linux::power::decode_prepare_for_sleep;
/// assert_eq!(decode_prepare_for_sleep(true), PowerEvent::WillSleep);
/// assert_eq!(decode_prepare_for_sleep(false), PowerEvent::DidWake);
/// ```
#[must_use]
pub const fn decode_prepare_for_sleep(start: bool) -> PowerEvent {
    if start {
        PowerEvent::WillSleep
    } else {
        PowerEvent::DidWake
    }
}

/// NetworkManager's `NMState`: 0 unknown, 10 asleep, 20 disconnected,
/// 30 disconnecting, 40 connecting, 50 connected (local), 60 connected
/// (site), 70 connected (global). Only 70 is internet access; 50 and 60 are
/// local-only; anything unlisted is unknown.
///
/// ```
/// use tokenmon_platform::power::NetworkLevel;
/// use tokenmon_platform_linux::power::network_level_from_nm_state;
/// assert!(network_level_from_nm_state(70).is_satisfied());
/// assert_eq!(network_level_from_nm_state(60), NetworkLevel::LocalAccess);
/// assert_eq!(network_level_from_nm_state(20), NetworkLevel::None);
/// ```
#[must_use]
pub const fn network_level_from_nm_state(state: u32) -> NetworkLevel {
    match state {
        10 | 20 | 30 | 40 => NetworkLevel::None,
        50 | 60 => NetworkLevel::LocalAccess,
        70 => NetworkLevel::InternetAccess,
        _ => NetworkLevel::Unknown,
    }
}

/// Remembers the last reachability sent and passes on only changes, so the
/// several NetworkManager transitions that mean the same thing (50, 60, then 70
/// is one "satisfied" edge) reach the gate once.
#[derive(Debug, Clone, Copy, Default)]
pub struct NetworkFilter {
    last: Option<bool>,
}

impl NetworkFilter {
    /// A filter that has sent nothing yet, so the first reading is forwarded.
    #[must_use]
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// The reachability to forward for NetworkManager state `state`, or
    /// `None` when it is unchanged (or unknown, which says nothing).
    pub fn accept(&mut self, state: u32) -> Option<bool> {
        let level = network_level_from_nm_state(state);
        if level == NetworkLevel::Unknown {
            return None;
        }
        let satisfied = level.is_satisfied();
        (self.last != Some(satisfied)).then(|| {
            self.last = Some(satisfied);
            satisfied
        })
    }
}
