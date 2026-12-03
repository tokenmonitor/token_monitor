//! Launch at login through an XDG autostart entry
//! (`~/.config/autostart/tokenmon.desktop`).
//!
//! The decisions are pure and tested everywhere: [`quote_exec_arg`] and
//! [`split_exec`] follow the Desktop Entry `Exec` quoting rules,
//! [`render_desktop_entry`] writes the file, [`entry_state`] reads back
//! whether it is enabled. [`DesktopAutostart`] is the
//! [`LoginItemService`] over a path.
//!
//! An entry the user disabled in their desktop's settings (`Hidden=true`, or
//! GNOME's `X-GNOME-Autostart-enabled=false`) reads as
//! [`LoginItemStatus::RequiresApproval`]; [`LoginItemService::register`]
//! rewrites it enabled.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;
use tokenmon_platform::shell::autostart::BACKGROUND_FLAG;
use tokenmon_platform::shell::{LoginItemService, LoginItemStatus, ShellError};

/// What the entry file says about being enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryState {
    /// The entry is active.
    Enabled,
    /// `Hidden=true` or `X-GNOME-Autostart-enabled=false`: the user turned it off.
    Disabled,
}

/// The executable to autostart: `$APPIMAGE` when set to an absolute path (the
/// AppImage file, not the temporary mount the process runs from), else the
/// running executable.
///
/// ```
/// use std::path::PathBuf;
/// use tokenmon_platform_linux::autostart::autostart_exe;
/// let env = |k: &str| (k == "APPIMAGE").then(|| "/opt/TokenMon.AppImage".into());
/// assert_eq!(autostart_exe(env, PathBuf::from("/tmp/.mount_x/AppRun")), PathBuf::from("/opt/TokenMon.AppImage"));
/// ```
pub fn autostart_exe(get: impl Fn(&str) -> Option<OsString>, current_exe: PathBuf) -> PathBuf {
    get("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or(current_exe)
}

const SPECIAL: &[char] = &[
    ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')',
    '`',
];

/// Quotes one argument for a `.desktop` `Exec=` line. Arguments with reserved
/// characters are double-quoted, with `"`, `` ` ``, `$` and `\` backslash
/// escaped and the whole string's backslashes doubled again for the
/// key-value layer, as the Desktop Entry spec requires; `%` becomes `%%`.
///
/// ```
/// use tokenmon_platform_linux::autostart::quote_exec_arg;
/// assert_eq!(quote_exec_arg("/usr/bin/tokenmon"), "/usr/bin/tokenmon");
/// assert_eq!(quote_exec_arg("/opt/My App/tm"), "\"/opt/My App/tm\"");
/// ```
#[must_use]
pub fn quote_exec_arg(arg: &str) -> String {
    let arg = arg.replace('%', "%%");
    if arg.is_empty() || arg.contains(SPECIAL) {
        let mut out = String::from("\"");
        for c in arg.chars() {
            match c {
                '"' | '`' | '$' => {
                    out.push_str("\\\\");
                    out.push(c);
                }
                '\\' => out.push_str("\\\\\\\\"),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    } else {
        arg
    }
}

/// Undoes the key-value layer of the Desktop Entry format: a doubled backslash
/// is one, and `\s`, `\n`, `\t`, `\r` are a space, newline, tab and carriage return.
fn unescape_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Splits an `Exec=` value back into arguments (the inverse of joining
/// [`quote_exec_arg`] results). `%%` becomes `%`; other field codes stay as written.
///
/// ```
/// use tokenmon_platform_linux::autostart::{quote_exec_arg, split_exec};
/// let line = format!("{} --background", quote_exec_arg("/opt/My App/tm"));
/// assert_eq!(split_exec(&line), ["/opt/My App/tm", "--background"]);
/// ```
#[must_use]
pub fn split_exec(exec: &str) -> Vec<String> {
    let text = unescape_value(exec);
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                in_word = true;
            }
            '\\' if quoted && matches!(chars.peek(), Some('"' | '`' | '$' | '\\')) => {
                cur.extend(chars.next());
            }
            ' ' | '\t' if !quoted => {
                if in_word {
                    args.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '%' if chars.peek() == Some(&'%') => {
                chars.next();
                cur.push('%');
                in_word = true;
            }
            c => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        args.push(cur);
    }
    args
}

/// The autostart entry for `exe`: starts the app in the tray (`--background`).
#[must_use]
pub fn render_desktop_entry(exe: &Path) -> String {
    let exec = format!(
        "{} {BACKGROUND_FLAG}",
        quote_exec_arg(&exe.to_string_lossy())
    );
    format!(
        "[Desktop Entry]\nType=Application\nName=TokenMon\nExec={exec}\nIcon=tokenmon\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

/// The value of `key` in the `[Desktop Entry]` group.
fn entry_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut in_main = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
        } else if in_main
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            return Some(v.trim());
        }
    }
    None
}

/// Whether the entry in `text` is enabled.
///
/// ```
/// use tokenmon_platform_linux::autostart::{entry_state, EntryState};
/// assert_eq!(entry_state("[Desktop Entry]\nHidden=true\n"), EntryState::Disabled);
/// assert_eq!(entry_state("[Desktop Entry]\nExec=x\n"), EntryState::Enabled);
/// ```
#[must_use]
pub fn entry_state(text: &str) -> EntryState {
    let hidden = entry_value(text, "Hidden").is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let gnome_off = entry_value(text, "X-GNOME-Autostart-enabled")
        .is_some_and(|v| v.eq_ignore_ascii_case("false"));
    if hidden || gnome_off {
        EntryState::Disabled
    } else {
        EntryState::Enabled
    }
}

/// The program path in the entry's `Exec=` line.
#[must_use]
pub fn entry_executable(text: &str) -> Option<String> {
    split_exec(entry_value(text, "Exec")?).into_iter().next()
}

/// [`LoginItemService`] over one `.desktop` file.
#[derive(Debug, Clone)]
pub struct DesktopAutostart {
    file: PathBuf,
    exe: PathBuf,
}

impl DesktopAutostart {
    /// Manages `file` (normally [`LinuxPaths::autostart_file`](crate::paths::LinuxPaths::autostart_file))
    /// so login starts `exe` (see [`autostart_exe`]).
    #[must_use]
    pub fn new(file: impl Into<PathBuf>, exe: impl Into<PathBuf>) -> Self {
        Self {
            file: file.into(),
            exe: exe.into(),
        }
    }

    fn read(&self) -> Result<Option<String>, ShellError> {
        match fs::read_to_string(&self.file) {
            Ok(text) => Ok(Some(text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(ShellError::LoginItem(format!(
                "{}: {e}",
                self.file.display()
            ))),
        }
    }

    /// Whether the entry points at a different executable than this one (the
    /// app was moved or reinstalled). `false` when there is no entry.
    ///
    /// # Errors
    /// [`ShellError::LoginItem`] when the file cannot be read.
    pub fn is_stale(&self) -> Result<bool, ShellError> {
        Ok(self
            .read()?
            .and_then(|t| entry_executable(&t))
            .is_some_and(|stored| Path::new(&stored) != self.exe))
    }

    fn write(&self, text: &str) -> io::Result<()> {
        let dir = self
            .file
            .parent()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        fs::create_dir_all(dir)?;
        let mut tmp = NamedTempFile::new_in(dir)?;
        tmp.write_all(text.as_bytes())?;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o644))?;
        tmp.persist(&self.file).map(drop).map_err(|e| e.error)
    }
}

impl LoginItemService for DesktopAutostart {
    fn register(&self) -> Result<(), ShellError> {
        let wanted = render_desktop_entry(&self.exe);
        if self.read()?.as_deref() == Some(wanted.as_str()) {
            return Ok(());
        }
        self.write(&wanted)
            .map_err(|e| ShellError::LoginItem(format!("{}: {e}", self.file.display())))
    }

    fn unregister(&self) -> Result<(), ShellError> {
        match fs::remove_file(&self.file) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(ShellError::LoginItem(format!(
                "{}: {e}",
                self.file.display()
            ))),
        }
    }

    fn status(&self) -> Result<LoginItemStatus, ShellError> {
        Ok(match self.read()? {
            None => LoginItemStatus::NotRegistered,
            Some(text) => match entry_state(&text) {
                EntryState::Enabled => LoginItemStatus::Enabled,
                EntryState::Disabled => LoginItemStatus::RequiresApproval,
            },
        })
    }
}
