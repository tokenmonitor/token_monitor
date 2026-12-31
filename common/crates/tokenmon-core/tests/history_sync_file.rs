//! The sealed file a Mac writes and its phone reads.

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone as _, Utc};
use tokenmon_core::ProviderId;
use tokenmon_core::history_sync::{
    HourUsed, MAX_DAYS, MAX_FILE_BYTES, MAX_LABEL_BYTES, MAX_MODEL_PARTS, ModelPart, ModelSplit,
    OpenError, ProviderHistory, Reading, SealError, SignInMark, Spend, SyncDay, SyncHistory,
    SyncKey, decode_history, open, seal,
};

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 7, 15, 12, 0, 0)
        .single()
        .expect("a real instant")
}

fn key(byte: u8) -> SyncKey {
    SyncKey::from_bytes(&[byte; 32]).expect("32 bytes")
}

/// One mark for every history built here, so that two are equal.
fn mark() -> SignInMark {
    static MARK: std::sync::OnceLock<SignInMark> = std::sync::OnceLock::new();
    *MARK.get_or_init(|| SignInMark::generate().expect("random"))
}

fn history() -> SyncHistory {
    let mut hours = [0.0; 24];
    hours[9] = 4.5;
    SyncHistory {
        written_at: now(),
        providers: vec![ProviderHistory {
            provider: ProviderId::Claude,
            account: key(1).account_code(ProviderId::Claude, "org-1"),
            pooled: false,
            sign_in: mark(),
            last: Reading {
                at: now(),
                day_percent: 41.5,
                resets_at: Some(now() + TimeDelta::days(3)),
                window_starts_at: None,
                hour_percent: Some(12.0),
            },
            hour_used: Some(HourUsed {
                hour: 14,
                used: 4.5,
            }),
            days: vec![SyncDay {
                date: NaiveDate::from_ymd_opt(2026, 7, 15).expect("a real date"),
                used: 7.25,
                hours,
            }],
            models: ModelSplit::from_weights([("Opus", 3.0), ("Sonnet", 1.0)], true),
        }],
        spend: vec![Spend {
            provider: ProviderId::Claude,
            usd: 18.4,
            estimated: true,
        }],
    }
}

/// The phone reads what the Mac sealed.
#[test]
fn a_sealed_history_opens_with_its_key() {
    let file = seal(&history(), &key(1)).expect("seals");
    assert_eq!(open(&file, &key(1), now(), None), Ok(history()));
}

/// Each write draws a new nonce, so the same history gives different bytes.
#[test]
fn sealing_twice_gives_different_bytes() {
    let first = seal(&history(), &key(1)).expect("seals");
    let second = seal(&history(), &key(1)).expect("seals");
    assert_ne!(first, second);
}

/// Neither the account nor any figure can be read without the key.
#[test]
fn the_file_shows_nothing_in_the_clear() {
    let file = seal(&history(), &key(1)).expect("seals");
    for word in [&b"claude"[..], b"written_at", b"41.5", b"Sonnet", b"18.4"] {
        assert!(!file.windows(word.len()).any(|w| w == word));
    }
}

/// A file sealed with another key asks for pairing again.
#[test]
fn another_key_is_told_apart_from_damage() {
    let file = seal(&history(), &key(1)).expect("seals");
    assert_eq!(open(&file, &key(2), now(), None), Err(OpenError::OtherKey));
}

/// A changed byte anywhere, or a file cut short anywhere, is refused.
#[test]
fn an_altered_or_short_file_is_refused() {
    let file = seal(&history(), &key(1)).expect("seals");
    for at in 0..file.len() {
        let mut altered = file.clone();
        altered[at] ^= 1;
        assert!(open(&altered, &key(1), now(), None).is_err(), "byte {at}");
        assert!(
            open(&file[..at], &key(1), now(), None).is_err(),
            "cut at {at}"
        );
    }
}

/// A newer format asks for an update; an unknown older one is damage.
#[test]
fn the_version_decides_what_the_user_is_told() {
    let mut file = seal(&history(), &key(1)).expect("seals");
    file[6] = 2;
    assert_eq!(
        open(&file, &key(1), now(), None),
        Err(OpenError::NewerVersion)
    );
    file[6] = 0;
    assert_eq!(open(&file, &key(1), now(), None), Err(OpenError::Damaged));
}

/// A file dated more than ten minutes ahead is not taken.
#[test]
fn a_file_from_the_future_is_refused() {
    let file = seal(&history(), &key(1)).expect("seals");
    let behind = |minutes| now() - TimeDelta::minutes(minutes);
    assert!(open(&file, &key(1), behind(9), None).is_ok());
    assert_eq!(
        open(&file, &key(1), behind(11), None),
        Err(OpenError::FromTheFuture)
    );
}

/// A restored old file does not replace newer history; the same file again is
/// taken.
#[test]
fn an_older_file_is_refused() {
    let file = seal(&history(), &key(1)).expect("seals");
    let held = |later| Some(now() + TimeDelta::seconds(later));
    assert!(open(&file, &key(1), now(), held(0)).is_ok());
    assert_eq!(open(&file, &key(1), now(), held(1)), Err(OpenError::Older));
}

/// An oversized file is refused before it is read.
#[test]
fn an_oversized_file_is_refused() {
    let file = vec![0; MAX_FILE_BYTES + 1];
    assert_eq!(open(&file, &key(1), now(), None), Err(OpenError::TooLarge));
}

/// A history outside the limits is neither sealed nor decoded.
#[test]
fn a_history_outside_the_limits_is_refused() {
    let day = history().providers[0].days[0].clone();
    let breaks: [fn(&mut SyncHistory); 6] = [
        |h| h.providers[0].days[0].used = -1.0,
        |h| h.providers[0].days[0].hours[3] = -0.5,
        |h| h.providers[0].last.day_percent = -1.0,
        |h| h.providers[0].last.hour_percent = Some(-1.0),
        |h| {
            let again = h.providers[0].days[0].clone();
            h.providers[0].days.push(again);
        },
        |h| {
            let again = h.providers[0].clone();
            h.providers.push(again);
        },
    ];
    for (i, break_it) in breaks.iter().enumerate() {
        let mut wrong = history();
        break_it(&mut wrong);
        assert_eq!(seal(&wrong, &key(1)), Err(SealError::Invalid), "case {i}");
        let json = serde_json::to_vec(&wrong).expect("json");
        assert_eq!(decode_history(&json), None, "case {i}");
    }
    let mut long = history();
    long.providers[0].days = std::iter::successors(Some(day.date), NaiveDate::pred_opt)
        .take(MAX_DAYS + 1)
        .map(|date| SyncDay {
            date,
            ..day.clone()
        })
        .collect();
    assert_eq!(seal(&long, &key(1)), Err(SealError::Invalid));
    long.providers[0].days.truncate(MAX_DAYS);
    assert!(seal(&long, &key(1)).is_ok());
}

fn part(label: &str, weight: f64) -> ModelPart {
    ModelPart {
        label: label.to_owned(),
        weight,
    }
}

/// The file takes a model split only on Claude's history, of one to eight
/// named families whose shares add up to 1, and one spend row per spender.
#[test]
fn a_model_split_or_spend_outside_the_limits_is_refused() {
    fn parts(h: &mut SyncHistory) -> &mut Vec<ModelPart> {
        &mut h.providers[0].models.as_mut().expect("a split").parts
    }
    let breaks: [fn(&mut SyncHistory); 13] = [
        |h| h.providers[0].provider = ProviderId::Grok,
        |h| h.providers[0].pooled = true,
        |h| parts(h).clear(),
        |h| *parts(h) = (0..9).map(|i| part(&format!("m{i}"), 1.0 / 9.0)).collect(),
        |h| *parts(h) = vec![part("", 1.0)],
        |h| *parts(h) = vec![part(&"m".repeat(MAX_LABEL_BYTES + 1), 1.0)],
        |h| *parts(h) = vec![part("Op\nus", 1.0)],
        |h| *parts(h) = vec![part("Opus", 0.5), part("Opus", 0.5)],
        |h| *parts(h) = vec![part("Opus", 0.0), part("Sonnet", 1.0)],
        |h| *parts(h) = vec![part("Opus", 0.5), part("Sonnet", 0.4)],
        |h| h.spend[0].usd = -0.01,
        |h| h.spend.push(h.spend[0]),
        |h| *parts(h) = vec![part("Opus", 1.5), part("Sonnet", -0.5)],
    ];
    for (i, break_it) in breaks.iter().enumerate() {
        let mut wrong = history();
        break_it(&mut wrong);
        assert_eq!(seal(&wrong, &key(1)), Err(SealError::Invalid), "case {i}");
        let json = serde_json::to_vec(&wrong).expect("json");
        assert_eq!(decode_history(&json), None, "case {i}");
    }
    let mut most = history();
    *parts(&mut most) = (0..MAX_MODEL_PARTS)
        .map(|i| part(&format!("m{i}"), 0.125))
        .collect();
    parts(&mut most)[0].label = "m".repeat(MAX_LABEL_BYTES);
    assert!(seal(&most, &key(1)).is_ok());
}

/// The writer's weights, in any unit, become shares of the biggest eight; what
/// the file would refuse is left out.
#[test]
fn weights_become_shares_that_add_up_to_one() {
    let many: Vec<_> = (1..=10).map(|i| (format!("m{i}"), f64::from(i))).collect();
    let split = ModelSplit::from_weights(many, false).expect("a split");
    assert_eq!(split.parts.len(), MAX_MODEL_PARTS);
    assert_eq!(split.parts[0].label, "m10");
    let total: f64 = split.parts.iter().map(|p| p.weight).sum();
    assert!((total - 1.0).abs() < 1e-12, "{total}");
    let odd = [
        ("Opus", 2.0),
        ("", 1.0),
        ("Haiku", 0.0),
        ("Sonnet", f64::NAN),
    ];
    let split = ModelSplit::from_weights(odd, true).expect("a split");
    assert_eq!(split.parts, [part("Opus", 1.0)]);
    assert_eq!(ModelSplit::from_weights([("Opus", 0.0)], true), None);
}

/// One account has one code per key, and Grok's address is matched in any case.
#[test]
fn account_codes_match_only_for_one_account_and_key() {
    let code = |k: u8, p, id| key(k).account_code(p, id);
    let grok = code(1, ProviderId::Grok, "a@example.com");
    assert_eq!(code(1, ProviderId::Grok, " A@Example.COM "), grok);
    assert_ne!(code(1, ProviderId::Grok, "b@example.com"), grok);
    assert_ne!(code(2, ProviderId::Grok, "a@example.com"), grok);
    assert_ne!(code(1, ProviderId::Claude, "a@example.com"), grok);
    assert_ne!(
        code(1, ProviderId::Claude, "Org"),
        code(1, ProviderId::Claude, "org")
    );
    assert_eq!(code(1, ProviderId::Grok, "  "), None);
}

/// A key never prints its bytes.
#[test]
fn a_key_is_not_printed() {
    assert_eq!(format!("{:?}", key(7)), "SyncKey(..)");
    assert_eq!(SyncKey::from_bytes(&[0; 31]), None);
    assert_ne!(SyncKey::generate().expect("random"), key(0));
}
