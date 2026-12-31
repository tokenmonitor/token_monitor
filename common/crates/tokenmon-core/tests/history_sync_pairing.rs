//! The pairing code and the file's name.

use tokenmon_core::history_sync::{
    PairingError, SyncKey, file_name, pairing_code, read_pairing_code,
};

fn key() -> SyncKey {
    SyncKey::from_bytes(&[0xfb; 32]).expect("32 bytes")
}

/// The code is the version and the key, and reads back to the key.
#[test]
fn a_code_carries_the_key() {
    let code = pairing_code(&key());
    assert_eq!(code, format!("TMPAIR1:{}-_s", "-_v7".repeat(10)));
    assert_eq!(read_pairing_code(&code), Ok(key()));
}

/// Another code, a cut or padded key and stray text pair nothing; a later
/// version says so.
#[test]
fn only_a_whole_code_of_this_version_pairs() {
    let code = pairing_code(&key());
    let key_text = &code["TMPAIR1:".len()..];
    let refused = [
        String::new(),
        "https://tokenmon.app".to_owned(),
        key_text.to_owned(),
        format!("TMPAIR1:{}", &key_text[1..]),
        format!("{code}A"),
        format!("{code} "),
        format!("TMPAIR0:{key_text}"),
        format!("TMPAIR:{key_text}"),
        format!("TMPAIR1:{}", "+".repeat(43)),
    ];
    for code in refused {
        assert_eq!(
            read_pairing_code(&code),
            Err(PairingError::NotACode),
            "{code}"
        );
    }
    assert_eq!(
        read_pairing_code("TMPAIR2:anything"),
        Err(PairingError::NewerVersion)
    );
}

/// Each key names its own file, and the name does not carry the key.
#[test]
fn each_key_names_its_own_file() {
    let other = SyncKey::from_bytes(&[1; 32]).expect("32 bytes");
    let name = file_name(&key());
    assert_ne!(name, file_name(&other));
    assert!(name.starts_with("history-") && name.ends_with(".tmsync"));
    assert_eq!(name.len(), "history-".len() + 16 + ".tmsync".len());
}
