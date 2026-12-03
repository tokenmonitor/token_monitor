#![allow(missing_docs)]

use tokenmon_core::confirm::{cancel, yes};
use tokenmon_core::i18n::with_language;

/// The Yes and Cancel buttons are English by default and follow the language.
#[test]
fn test_buttons_follow_the_language() {
    assert_eq!(yes(), "Yes");
    assert_eq!(cancel(), "Cancel");
    with_language("de", || {
        assert_eq!(yes(), "Ja");
        assert_eq!(cancel(), "Abbrechen");
    });
}
