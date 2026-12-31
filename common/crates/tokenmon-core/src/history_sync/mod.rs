//! Usage history a Mac hands to its phone: the sealed file the Mac writes,
//! and how the phone joins it to its own readings.
//!
//! The file holds percentages, times and account codes. It holds no token,
//! name or address.

mod account;
mod file;
mod key;
mod merge;
mod pairing;
mod writer;

pub use account::{KeptApart, ResetEvidence, SameAccountAnswer, SignInMark, reset_evidence};
pub use file::{
    CLOCK_SKEW_SECS, FORMAT_VERSION, HourUsed, MAX_DAYS, MAX_FILE_BYTES, MAX_LABEL_BYTES,
    MAX_MODEL_PARTS, ModelPart, ModelSplit, OpenError, ProviderHistory, Reading, SealError, Spend,
    SyncDay, SyncHistory, decode_history, open, seal,
};
pub use key::{AccountCode, KEY_BYTES, KeyError, SyncKey};
pub use merge::{Merged, PhoneHistory, merge, spend_to_show};
pub use pairing::{PairingError, file_name, pairing_code, read_pairing_code};
pub use writer::{FOLDER, HistoryWriter, MIN_WRITE_GAP_SECS, Offered, Urgency, WriteError};
