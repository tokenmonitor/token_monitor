//! Whether a Mac's history of a provider and a phone's are one account's.
//!
//! Account codes settle it where both devices have one. Where either does not,
//! the user is asked, and the answer covers the two sign-ins it was given for.

use aws_lc_rs::rand;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::file::Reading;
use super::key::{AccountCode, KeyError};
use crate::storage::SKEW_SECS;

/// A random mark of one sign-in to a provider, to be replaced at each sign-out
/// and new sign-in. It is drawn from nothing the sign-in holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInMark([u8; 16]);

impl SignInMark {
    /// A new mark.
    ///
    /// # Errors
    /// The system gave no random bytes.
    pub fn generate() -> Result<Self, KeyError> {
        let mut bytes = [0; 16];
        rand::fill(&mut bytes).map_err(|_| KeyError)?;
        Ok(Self(bytes))
    }
}

/// The user's answer to "Is this the same account as on your Mac?".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SameAccountAnswer {
    /// The Mac's sign-in the question was about.
    pub mac: SignInMark,
    /// The phone's.
    pub phone: SignInMark,
    /// Whether the user said yes.
    pub same: bool,
}

/// Why two histories are not joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeptApart {
    /// The two devices name different accounts. No answer overrides this.
    OtherAccount,
    /// The user said these sign-ins are not one account. They can change it.
    Declined,
    /// The devices cannot tell, and the user has not been asked about these
    /// two sign-ins: ask.
    Unanswered,
}

/// The Mac's and the phone's account of one provider, and what the user said.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sides {
    pub(crate) mac_account: Option<AccountCode>,
    pub(crate) mac_sign_in: SignInMark,
    pub(crate) phone_account: Option<AccountCode>,
    pub(crate) phone_sign_in: SignInMark,
    pub(crate) answer: Option<SameAccountAnswer>,
}

/// `Ok` when the two histories may be joined.
pub(crate) fn may_join(sides: Sides) -> Result<(), KeptApart> {
    if let (Some(mac), Some(phone)) = (sides.mac_account, sides.phone_account) {
        return if mac == phone {
            Ok(())
        } else {
            Err(KeptApart::OtherAccount)
        };
    }
    let answer = sides
        .answer
        .filter(|a| a.mac == sides.mac_sign_in && a.phone == sides.phone_sign_in);
    match answer {
        Some(answer) if answer.same => Ok(()),
        Some(_) => Err(KeptApart::Declined),
        None => Err(KeptApart::Unanswered),
    }
}

/// What the weekly reset times say about two readings being one account's, to
/// word the question with. It never joins anything by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetEvidence {
    /// Both windows are running and reset at the same time.
    Agrees,
    /// Both windows are running and reset at different times.
    Differs,
    /// A reading names no reset, or its window has ended.
    Unknown,
}

/// Compares when the windows of the Mac's and the phone's readings reset.
///
/// # Examples
///
/// ```
/// use chrono::{TimeDelta, TimeZone as _, Utc};
/// use tokenmon_core::history_sync::{Reading, ResetEvidence, reset_evidence};
///
/// let now = Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0).unwrap();
/// let read = |days| Reading {
///     at: now,
///     day_percent: 10.0,
///     resets_at: Some(now + TimeDelta::days(days)),
///     window_starts_at: None,
///     hour_percent: None,
/// };
/// assert_eq!(reset_evidence(&read(3), &read(3), now), ResetEvidence::Agrees);
/// assert_eq!(reset_evidence(&read(3), &read(5), now), ResetEvidence::Differs);
/// ```
pub fn reset_evidence(mac: &Reading, phone: &Reading, now: DateTime<Utc>) -> ResetEvidence {
    let running = |reading: &Reading| reading.resets_at.filter(|at| *at > now);
    match (running(mac), running(phone)) {
        (Some(mac), Some(phone)) if (mac - phone).num_seconds().abs() <= SKEW_SECS => {
            ResetEvidence::Agrees
        }
        (Some(_), Some(_)) => ResetEvidence::Differs,
        _ => ResetEvidence::Unknown,
    }
}
