//! The pace caption against the vectors shared with the Swift app.

use tokenmon_core::usage::{DailyBudget, PaceHeadroom};

/// Every case in `common/testdata/pace_captions.json` renders exactly the
/// expected caption. The Swift tests load the same file, so the wording of the
/// two apps cannot drift apart.
#[test]
fn test_pace_caption_matches_the_shared_vectors() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../testdata/pace_captions.json"
    );
    let text = std::fs::read_to_string(path).expect("the shared vectors file is committed");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("the vectors are valid JSON");
    let cases = doc["cases"].as_array().expect("cases is an array");
    assert!(cases.len() >= 9, "the vectors file lost cases");
    for case in cases {
        let num = |key: &str| case[key].as_f64().expect("numeric field");
        let pace = PaceHeadroom {
            daily_budget: num("daily_budget"),
            earned: num("earned"),
            period_consumed: num("period_consumed"),
            headroom_today: num("headroom_today"),
            resets_at: None,
        };
        let expected = case["expected"].as_str().map(str::to_owned);
        assert_eq!(
            DailyBudget::pace_caption(&pace),
            expected,
            "case: {}",
            case["name"]
        );
    }
}
