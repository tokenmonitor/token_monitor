//! The Mac's key and sign-in marks for iPhone sync.

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};

use tokenmon_app::sync::{EndMark, PhoneSync, TurnOffError, TurnOnError};
use tokenmon_core::history_sync::pairing_code;
use tokenmon_core::{AuthEvent, AuthEventListener, ProviderId};
use tokenmon_platform::secrets::{FakeEncryptor, Vault};

fn sync_in(dir: &Path, encryptor: &Arc<FakeEncryptor>) -> Arc<PhoneSync> {
    let encryptor = Arc::clone(encryptor);
    Arc::new(PhoneSync::new(Arc::new(Vault::new(dir, encryptor))))
}

/// Sync is off until turned on; the key then stays, also after a restart, and
/// turning off ends it.
#[test]
fn the_key_lasts_until_sync_is_turned_off() {
    let dir = tempfile::tempdir().expect("tempdir");
    let encryptor = Arc::new(FakeEncryptor::default());
    let sync = sync_in(dir.path(), &encryptor);
    assert_eq!(sync.key(), None);

    let key = sync.turn_on().expect("on");
    assert_eq!(sync.turn_on(), Ok(key.clone()));
    assert_eq!(sync_in(dir.path(), &encryptor).key(), Some(key.clone()));

    assert_eq!(sync.turn_off(), Ok(()));
    assert_eq!(sync.key(), None);
    assert_ne!(sync.turn_on(), Ok(key));
}

/// A vault that cannot keep the key leaves sync off, with no mark either.
#[test]
fn an_unsaved_key_leaves_sync_off() {
    let dir = tempfile::tempdir().expect("tempdir");
    let encryptor = Arc::new(FakeEncryptor::default());
    encryptor.set_fail_protect(true);
    let sync = sync_in(dir.path(), &encryptor);

    assert_eq!(sync.turn_on(), Err(TurnOnError::NotSaved));
    assert_eq!(sync.key(), None);
    assert_eq!(sync.mark(ProviderId::Claude), None);
}

/// A vault that cannot drop the key says so, and sync still shows as on.
#[test]
fn a_refused_removal_leaves_sync_on() {
    let dir = tempfile::tempdir().expect("tempdir");
    let encryptor = Arc::new(FakeEncryptor::default());
    let sync = sync_in(dir.path(), &encryptor);
    let key = sync.turn_on().expect("on");
    encryptor.set_fail_protect(true);

    assert_eq!(sync.turn_off(), Err(TurnOffError));
    assert_eq!(sync.key(), Some(key));
}

/// A sign-in keeps one mark until the account goes. Cursor's sign-in ends
/// Grok's mark too, since the shared pool is read with it, and no other's.
#[test]
fn a_mark_ends_with_its_sign_in() {
    let dir = tempfile::tempdir().expect("tempdir");
    let sync = sync_in(dir.path(), &Arc::new(FakeEncryptor::default()));
    let mark = |provider| sync.mark(provider).expect("a mark");
    let (claude, grok) = (mark(ProviderId::Claude), mark(ProviderId::Grok));
    assert_ne!(claude, grok);
    assert_eq!(mark(ProviderId::Claude), claude);

    let watch = |provider| EndMark {
        sync: Arc::clone(&sync),
        provider,
    };
    watch(ProviderId::Claude).on_auth_event(AuthEvent::SignedOut);
    assert_ne!(mark(ProviderId::Claude), claude);
    assert_eq!(mark(ProviderId::Grok), grok);

    let claude = mark(ProviderId::Claude);
    watch(ProviderId::Cursor).on_auth_event(AuthEvent::AccountReset);
    assert_ne!(mark(ProviderId::Grok), grok);
    assert_eq!(mark(ProviderId::Claude), claude);

    let grok = mark(ProviderId::Grok);
    watch(ProviderId::Grok).on_auth_event(AuthEvent::AccountReset);
    assert_ne!(mark(ProviderId::Grok), grok);
}

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("lock").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The key, its code and the marks are in the vault file only, sealed, and in
/// no log line.
#[test]
fn the_secrets_stay_in_the_vault() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = Captured::default();
    let sink = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || sink.clone())
        .finish();
    let secrets = tracing::subscriber::with_default(subscriber, || {
        let sync = sync_in(dir.path(), &Arc::new(FakeEncryptor::default()));
        let key = sync.turn_on().expect("on");
        let mark = sync.mark(ProviderId::Grok).expect("a mark");
        let code = pairing_code(&key);
        let text = serde_json::to_string(&mark).expect("text");
        tracing::info!(?sync, "captured");
        [code["TMPAIR1:".len()..].to_owned(), code, text]
    });

    let logged = String::from_utf8(log.0.lock().expect("lock").clone()).expect("text");
    assert!(logged.contains("captured"));
    let files: Vec<_> = std::fs::read_dir(dir.path())
        .expect("a directory")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    let stored = std::fs::read(&files[0]).expect("a file");
    for secret in secrets {
        assert!(!logged.contains(&secret), "a secret was logged");
        assert!(
            !stored.windows(secret.len()).any(|w| w == secret.as_bytes()),
            "a secret is in the clear"
        );
    }
}
