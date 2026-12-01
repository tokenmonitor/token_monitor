#![allow(missing_docs)]

use tokenmon_core::confirm::question;

/// Every client words the quit and sign-out confirmation the same way.
#[test]
fn test_confirm_question_wording() {
    assert_eq!(
        question("quit TokenMon"),
        "Are you sure you want to quit TokenMon?"
    );
    assert_eq!(
        question("sign out of Claude"),
        "Are you sure you want to sign out of Claude?"
    );
}
