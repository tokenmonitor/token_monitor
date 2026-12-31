//! Fuzzes the reader of the file a Mac hands to its phone, and the join.
//!
//! Invariants: opening any bytes returns, never panics; a history that decodes
//! seals and opens to an equal one; joining any decoded history with the
//! phone's readings returns.
#![no_main]

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{TimeZone as _, Utc};
use libfuzzer_sys::fuzz_target;
use tokenmon_core::history_sync::{
    PhoneHistory, SameAccountAnswer, SyncKey, decode_history, merge, open, pairing_code,
    read_pairing_code, seal, spend_to_show,
};
use tokenmon_core::{Clock, ManualClock};

fuzz_target!(|data: &[u8]| {
    let key = SyncKey::from_bytes(&[7; 32]).expect("32 bytes");
    let now = Utc.with_ymd_and_hms(2026, 10, 10, 12, 0, 0).unwrap();
    assert!(
        open(data, &key, now, None).is_err(),
        "nothing opens unsealed"
    );
    if let Some(read) = std::str::from_utf8(data)
        .ok()
        .and_then(|code| read_pairing_code(code).ok())
    {
        assert_eq!(pairing_code(&read).as_bytes(), data, "one code per key");
    }
    let Some(history) = decode_history(data) else {
        return;
    };
    let file = seal(&history, &key).expect("a decoded history seals");
    let written = history.written_at;
    assert_eq!(open(&file, &key, written, None), Ok(history.clone()));

    let clock: Arc<dyn Clock> = Arc::new(ManualClock::new(now));
    let days = BTreeMap::new();
    let readings: Vec<_> = history.providers.iter().map(|p| p.last).collect();
    for mac in &history.providers {
        let phone = PhoneHistory {
            account: mac.account,
            sign_in: mac.sign_in,
            // Where the Mac names no account, a yes gets the join reached.
            answer: Some(SameAccountAnswer {
                mac: mac.sign_in,
                phone: mac.sign_in,
                same: true,
            }),
            days: &days,
            readings: &readings,
        };
        let _ = merge(mac, Some(phone), 7, &clock);
        let _ = merge(mac, None, 7, &clock);
    }
    let apart: Vec<_> = history.providers.iter().map(|p| p.provider).collect();
    let _ = spend_to_show(&history, &apart, true, &clock);
    let shown = spend_to_show(&history, &[], false, &clock);
    assert!(shown.len() <= history.spend.len());
});
