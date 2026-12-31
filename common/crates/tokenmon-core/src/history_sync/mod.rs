//! Usage history a Mac hands to its phone: the sealed file the Mac writes.
//!
//! The file holds percentages, times and account codes. It holds no token,
//! name or address.

mod file;
mod key;

pub use file::{
    CLOCK_SKEW_SECS, FORMAT_VERSION, MAX_DAYS, MAX_FILE_BYTES, OpenError, ProviderHistory, Reading,
    SealError, SyncDay, SyncHistory, decode_history, open, seal,
};
pub use key::{AccountCode, KEY_BYTES, KeyError, SyncKey};
