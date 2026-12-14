#![cfg_attr(not(unix), allow(missing_docs))]
#![cfg(unix)]
//! XDG autostart entry: rendering, Exec quoting, state reading and the login-item service.

use std::path::{Path, PathBuf};

use tokenmon_platform::shell::{LoginItemService, LoginItemStatus};
use tokenmon_platform_linux::autostart::{
    DesktopAutostart, EntryState, autostart_exe, entry_executable, entry_state, quote_exec_arg,
    render_desktop_entry, split_exec,
};

fn service(dir: &Path, exe: &str) -> DesktopAutostart {
    DesktopAutostart::new(dir.join("autostart").join("tokenmon.desktop"), exe)
}

/// Plain paths stay bare; paths with spaces or shell characters are quoted and escaped.
#[test]
fn exec_arguments_are_quoted_when_needed() {
    assert_eq!(quote_exec_arg("/usr/bin/tokenmon"), "/usr/bin/tokenmon");
    assert_eq!(quote_exec_arg("/opt/My App/tm"), "\"/opt/My App/tm\"");
    assert_eq!(quote_exec_arg("100%"), "100%%");
    assert_eq!(quote_exec_arg(""), "\"\"");
    assert_eq!(quote_exec_arg("a\"b"), "\"a\\\\\"b\"");
}

/// Quoting then splitting returns the original arguments, including awkward ones.
#[test]
fn quote_and_split_round_trip() {
    for arg in [
        "/usr/bin/tokenmon",
        "/opt/My App/Token Mon",
        "/home/a b/$HOME/`x`",
        "quote\"inside",
        "back\\slash path",
        "50%off",
        "tab\there",
        "(parens)&amp;;|<>*?#~'",
    ] {
        let line = format!("{} --background", quote_exec_arg(arg));
        assert_eq!(
            split_exec(&line),
            [arg.to_owned(), "--background".to_owned()],
            "{arg:?}"
        );
    }
}

/// The rendered entry starts in the tray and the executable can be read back from it.
#[test]
fn rendered_entry_runs_in_background_and_reads_back() {
    let text = render_desktop_entry(Path::new("/opt/My App/tokenmon"));
    assert!(text.starts_with("[Desktop Entry]\n"));
    assert!(text.contains("Exec=\"/opt/My App/tokenmon\" --background\n"));
    assert_eq!(
        entry_executable(&text).as_deref(),
        Some("/opt/My App/tokenmon")
    );
    assert_eq!(entry_state(&text), EntryState::Enabled);
}

/// `Hidden=true` and `X-GNOME-Autostart-enabled=false` read as disabled in any case, but
/// only inside the main group.
#[test]
fn disabled_markers_are_honored() {
    for text in [
        "[Desktop Entry]\nHidden=true\n",
        "[Desktop Entry]\nHidden=TRUE\n",
        "[Desktop Entry]\nX-GNOME-Autostart-enabled=false\n",
        "[Desktop Entry]\nExec=x\nX-GNOME-Autostart-enabled = False\n",
    ] {
        assert_eq!(entry_state(text), EntryState::Disabled, "{text:?}");
    }
    assert_eq!(
        entry_state("[Desktop Entry]\nHidden=false\n"),
        EntryState::Enabled
    );
    assert_eq!(
        entry_state("[Desktop Entry]\nExec=x\n[Desktop Action a]\nHidden=true\n"),
        EntryState::Enabled
    );
}

/// `$APPIMAGE` wins over the running executable when it is an absolute path; relative or empty values are ignored.
#[test]
fn appimage_path_is_preferred() {
    let cur = PathBuf::from("/tmp/.mount_x/AppRun");
    let with = |v: &'static str| move |k: &str| (k == "APPIMAGE").then(|| v.into());
    assert_eq!(
        autostart_exe(with("/home/a/TokenMon.AppImage"), cur.clone()),
        Path::new("/home/a/TokenMon.AppImage")
    );
    assert_eq!(autostart_exe(with("rel/x"), cur.clone()), cur);
    assert_eq!(autostart_exe(with(""), cur.clone()), cur);
    assert_eq!(autostart_exe(|_| None, cur.clone()), cur);
}

/// Registering creates the autostart directory and an enabled entry; status reports Enabled.
#[test]
fn register_creates_the_entry() {
    let dir = tempfile::tempdir().expect("tempdir");
    let svc = service(dir.path(), "/usr/bin/tokenmon");
    assert_eq!(
        svc.status().expect("status"),
        LoginItemStatus::NotRegistered
    );
    svc.register().expect("register");
    assert_eq!(svc.status().expect("status"), LoginItemStatus::Enabled);
}

/// Registering twice leaves the file untouched the second time (same inode and mtime content).
#[test]
fn register_is_idempotent() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().expect("tempdir");
    let svc = service(dir.path(), "/usr/bin/tokenmon");
    svc.register().expect("first");
    let file = dir.path().join("autostart/tokenmon.desktop");
    let before = std::fs::metadata(&file).expect("meta").ino();
    svc.register().expect("second");
    assert_eq!(std::fs::metadata(&file).expect("meta").ino(), before);
}

/// Unregistering removes the entry and succeeds when it is already gone.
#[test]
fn unregister_removes_and_is_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let svc = service(dir.path(), "/usr/bin/tokenmon");
    svc.register().expect("register");
    svc.unregister().expect("unregister");
    assert_eq!(
        svc.status().expect("status"),
        LoginItemStatus::NotRegistered
    );
    svc.unregister().expect("again");
}

/// An entry the user disabled elsewhere reads as needing approval, and registering re-enables it.
#[test]
fn user_disabled_entry_is_reported_and_re_enabled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let svc = service(dir.path(), "/usr/bin/tokenmon");
    svc.register().expect("register");
    let file = dir.path().join("autostart/tokenmon.desktop");
    let text = std::fs::read_to_string(&file).expect("read");
    std::fs::write(&file, text.replace("enabled=true", "enabled=false")).expect("write");
    assert_eq!(
        svc.status().expect("status"),
        LoginItemStatus::RequiresApproval
    );
    svc.register().expect("re-enable");
    assert_eq!(svc.status().expect("status"), LoginItemStatus::Enabled);
}

/// A moved install is detected as stale and registering rewrites it with the new path.
#[test]
fn stale_path_is_detected_and_rewritten() {
    let dir = tempfile::tempdir().expect("tempdir");
    service(dir.path(), "/old/tokenmon")
        .register()
        .expect("register old");
    let svc = service(dir.path(), "/new/tokenmon");
    assert!(svc.is_stale().expect("stale check"));
    svc.register().expect("rewrite");
    assert!(!svc.is_stale().expect("stale check"));
    let text =
        std::fs::read_to_string(dir.path().join("autostart/tokenmon.desktop")).expect("read");
    assert_eq!(entry_executable(&text).as_deref(), Some("/new/tokenmon"));
}

/// The entry file is world-readable (0644) like other desktop files.
#[test]
fn entry_file_mode_is_0644() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().expect("tempdir");
    service(dir.path(), "/usr/bin/tokenmon")
        .register()
        .expect("register");
    let mode = std::fs::metadata(dir.path().join("autostart/tokenmon.desktop"))
        .expect("meta")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o644);
}

/// `Exec=` values written by other tools: desktop-entry escapes (`\s`, `\n`,
/// `\t`, `\r`, any other escaped character, a trailing backslash), quoted
/// escapes, `%%`, tabs and repeated separators all split as the spec says.
#[test]
fn split_exec_reads_escapes_written_by_other_tools() {
    // `\s` unescapes to a space before splitting, so unquoted it separates.
    assert_eq!(split_exec(r"/opt/a\sb --x"), ["/opt/a", "b", "--x"]);
    assert_eq!(split_exec(r#""/opt/a\sb""#), ["/opt/a b"]);
    assert_eq!(
        split_exec(r#""line\nbreak" "t\tab" "c\rr""#),
        ["line\nbreak", "t\tab", "c\rr"]
    );
    assert_eq!(split_exec(r"a\;b"), ["a;b"]);
    assert_eq!(split_exec("trailing\\"), ["trailing\\"]);
    assert_eq!(split_exec("\"say \\\\\"hi\\\\\"\""), ["say \"hi\""]);
    assert_eq!(split_exec("100%% \t  --flag   "), ["100%", "--flag"]);
    assert_eq!(split_exec("%u"), ["%u"]);
    assert_eq!(split_exec("   "), Vec::<String>::new());
}

/// An entry path that cannot be read, written or removed (a directory, or a
/// parent that is a file) is reported as a login-item error, never a panic or
/// a silent success.
#[test]
fn unreadable_or_unwritable_entries_are_errors() {
    let dir = tempfile::tempdir().unwrap();

    // The entry path is a directory with something in it.
    let as_dir = dir.path().join("entry.desktop");
    std::fs::create_dir_all(as_dir.join("inside")).unwrap();
    let s = DesktopAutostart::new(&as_dir, "/usr/bin/tokenmon");
    assert!(s.is_stale().is_err());
    assert!(s.register().is_err());
    assert!(s.unregister().is_err());

    // The entry's parent is a file, so the folder cannot be created.
    let file = dir.path().join("plain-file");
    std::fs::write(&file, b"x").unwrap();
    let s = DesktopAutostart::new(file.join("tokenmon.desktop"), "/usr/bin/tokenmon");
    assert!(s.register().is_err());

    // Registering twice leaves the identical entry in place.
    let s = service(dir.path(), "/usr/bin/tokenmon");
    s.register().unwrap();
    s.register().unwrap();
    assert!(!s.is_stale().unwrap());
    s.unregister().unwrap();
    s.unregister().unwrap();
}
