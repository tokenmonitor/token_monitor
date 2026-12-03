//! Pure notification planning: capabilities and call arguments.

use tokenmon_core::tr;
use tokenmon_platform::notify::{ToastContent, toast::xml_escape};

/// Application name shown by notification servers.
pub const APP_NAME: &str = "TokenMon";
/// The `.desktop` file id (without suffix) servers use to group and brand notifications.
pub const DESKTOP_ENTRY: &str = "tokenmon";
/// Themed icon name; the package installs it into the hicolor theme.
pub const ICON: &str = "tokenmon";
/// The action key a click on the notification body triggers (Desktop
/// Notifications spec).
pub const DEFAULT_ACTION: &str = "default";

/// What the notification server told us it supports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ServerCapabilities {
    /// `body`: the server shows the body text at all.
    pub body: bool,
    /// `body-markup`: the body is parsed as a markup subset, so it must be escaped.
    pub body_markup: bool,
    /// `actions`: the server offers actions (and so reports clicks).
    pub actions: bool,
}

impl ServerCapabilities {
    /// Reads the strings from `GetCapabilities`.
    ///
    /// ```
    /// use tokenmon_platform_linux::notify::ServerCapabilities;
    /// let caps = ServerCapabilities::from_list(["body", "actions", "persistence"]);
    /// assert!(caps.body && caps.actions && !caps.body_markup);
    /// ```
    pub fn from_list<I, S>(list: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        list.into_iter().fold(Self::default(), |mut caps, c| {
            match c.as_ref() {
                "body" => caps.body = true,
                "body-markup" => caps.body_markup = true,
                "actions" => caps.actions = true,
                _ => {}
            }
            caps
        })
    }
}

/// Arguments of one `Notify` call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notification {
    /// `app_name`.
    pub app_name: String,
    /// `replaces_id`: 0 for a new notification, else the one to update.
    pub replaces_id: u32,
    /// `app_icon`.
    pub icon: String,
    /// `summary`: the title.
    pub summary: String,
    /// `body`: escaped when the server renders markup, empty without `body` support.
    pub body: String,
    /// `actions`: flat `[key, label, key, label, ...]`; empty when unsupported.
    pub actions: Vec<String>,
    /// The `desktop-entry` hint.
    pub desktop_entry: String,
}

/// Plans the `Notify` call for `content` on a server with `caps`.
///
/// # Examples
///
/// ```
/// use tokenmon_platform::notify::ToastContent;
/// use tokenmon_platform_linux::notify::{ServerCapabilities, build_notification};
///
/// let content = ToastContent {
///     title: "TokenMon Alert".into(),
///     body: "Claude <80%> & more".into(),
///     tag: "t".into(),
///     launch_arguments: "provider=claude".into(),
/// };
/// let caps = ServerCapabilities::from_list(["body", "body-markup"]);
/// let n = build_notification(&content, caps, 0);
/// assert_eq!(n.body, "Claude &lt;80%&gt; &amp; more");
/// assert!(n.actions.is_empty());
/// ```
#[must_use]
pub fn build_notification(
    content: &ToastContent,
    caps: ServerCapabilities,
    replaces_id: u32,
) -> Notification {
    let body = match (caps.body, caps.body_markup) {
        (false, _) => String::new(),
        (true, true) => xml_escape(&content.body),
        (true, false) => content.body.clone(),
    };
    let actions = if caps.actions {
        vec![DEFAULT_ACTION.to_owned(), tr!("Open")]
    } else {
        Vec::new()
    };
    Notification {
        app_name: APP_NAME.to_owned(),
        replaces_id,
        icon: ICON.to_owned(),
        summary: content.title.clone(),
        body,
        actions,
        desktop_entry: DESKTOP_ENTRY.to_owned(),
    }
}
