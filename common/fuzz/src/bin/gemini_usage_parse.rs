//! Invariants: `parse_usage` never panics on any `agy usage --json` output;
//! every bucket's used percent is finite and within 0..=100; the snapshot's
//! headline and overview accessors are total and stay within 0..=100.
#![no_main]

use libfuzzer_sys::fuzz_target;
use tokenmon_provider_gemini::{WindowKind, parse_usage};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(snap) = parse_usage(text, chrono::DateTime::UNIX_EPOCH) {
        for group in &snap.groups {
            let _ = group.is_untouched();
            for kind in [WindowKind::FiveHour, WindowKind::Weekly] {
                if let Some(b) = group.bucket(kind) {
                    assert!((0.0..=100.0).contains(&b.used_percent()));
                }
            }
        }
        for p in [snap.headline_used_percent(), snap.overview_used_percent()]
            .into_iter()
            .flatten()
        {
            assert!((0.0..=100.0).contains(&p));
        }
        let _ = (snap.headline_resets_at(), snap.overview_resets_at());
    }
});
