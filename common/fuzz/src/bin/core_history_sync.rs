//! Fuzzes the reader of the file a Mac hands to its phone.
//!
//! Invariants: opening any bytes returns, never panics; a history that decodes
//! seals and opens to an equal one.
#![no_main]

use chrono::{TimeZone as _, Utc};
use libfuzzer_sys::fuzz_target;
use tokenmon_core::history_sync::{SyncKey, decode_history, open, seal};

fuzz_target!(|data: &[u8]| {
    let key = SyncKey::from_bytes(&[7; 32]).expect("32 bytes");
    let now = Utc.with_ymd_and_hms(2026, 10, 10, 12, 0, 0).unwrap();
    assert!(open(data, &key, now, None).is_err(), "nothing opens unsealed");
    let Some(history) = decode_history(data) else {
        return;
    };
    let file = seal(&history, &key).expect("a decoded history seals");
    let written = history.written_at;
    assert_eq!(open(&file, &key, written, None), Ok(history.clone()));
});
