//! The computer name in the "This PC" labels is chosen once at startup. Its own
//! test binary: the choice is process-global.

use tokenmon_core::usage::UsageSource;

/// Before a name is chosen the labels say PC; after `set_computer_name("Mac")` every
/// label says Mac, and a second choice is ignored.
#[test]
fn test_computer_name_is_chosen_once_and_drives_every_label() {
    assert_eq!(UsageSource::computer_name(), "PC");
    assert_eq!(UsageSource::ThisComputer.tag().as_deref(), Some("This PC"));
    UsageSource::set_computer_name("Mac");
    UsageSource::set_computer_name("Laptop");
    assert_eq!(UsageSource::computer_name(), "Mac");
    assert_eq!(UsageSource::ThisComputer.tag().as_deref(), Some("This Mac"));
    assert_eq!(
        UsageSource::ThisComputer.tokens_unit(),
        "tokens on this Mac"
    );
    assert_eq!(UsageSource::Account.tokens_unit(), "tokens");
}
