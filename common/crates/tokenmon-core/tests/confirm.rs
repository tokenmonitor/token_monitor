#![allow(missing_docs)]

use tokenmon_core::confirm::{quit_question, sign_out_question};
use tokenmon_core::i18n::with_language;

/// Every client words the quit and sign-out confirmation the same way.
#[test]
fn test_confirm_question_wording() {
    assert_eq!(quit_question(), "Are you sure you want to quit TokenMon?");
    assert_eq!(
        sign_out_question("Claude"),
        "Are you sure you want to sign out of Claude?"
    );
}

/// The question follows the selected language.
#[test]
fn test_confirm_question_is_translated() {
    with_language("de", || {
        assert_eq!(
            sign_out_question("Claude"),
            "Möchten Sie sich wirklich von Claude abmelden?"
        );
    });
}
