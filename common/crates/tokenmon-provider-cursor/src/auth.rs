//! Cursor sign-in and cookie-session configuration (spec 02 section 3.1).
//!
//! [`cursor_auth_config`] is the [`AuthConfig`] used by the Cursor session and,
//! unchanged, by Grokbot (which shares Cursor's session and its three-strike
//! counter). [`CursorSignIn`] carries the sign-in window constants and the two
//! URL classifiers the web-auth platform layer needs to detect when the user
//! has finished signing in.

use std::time::Duration;

use tokenmon_core::AuthConfig;
use tokenmon_core::net::{Domain, XAI_SIGN_IN_HOSTS};

/// Hosts whose cookies belong to the Cursor session. Also the sign-out hosts.
/// The first entry is the base host used to parse refreshed cookies.
pub const CURSOR_COOKIE_HOSTS: [&str; 4] = [
    "cursor.com",
    "cursor.sh",
    "authenticator.cursor.sh",
    "api2.cursor.sh",
];

/// Hosts of Cursor's own sign-in that are not Cursor cookie hosts, besides
/// [`XAI_SIGN_IN_HOSTS`]. Cursor's login page hands off through WorkOS
/// (`api.workos.com`) to either its AuthKit page (`authenticate.cursor.sh`) or
/// the xAI account page. An account on The X Subscription has its dashboard on
/// `grok.com`.
pub const CURSOR_AUTH_HOSTS: [&str; 4] = [
    "authenticator.cursor.sh",
    "authenticator.cursor.com",
    "api.workos.com",
    "grok.com",
];

/// Lowercase name of the one cookie that carries the Cursor session.
pub const SESSION_COOKIE_NAME_LOWER: &str = "workoscursorsessiontoken";

/// The [`AuthConfig`] of the Cursor cookie session (also used by Grokbot).
///
/// # Examples
///
/// ```
/// use tokenmon_provider_cursor::cursor_auth_config;
/// let cfg = cursor_auth_config();
/// assert_eq!(cfg.store_filename_prefix, "cursor_auth_");
/// assert!(cfg.is_essential("WorkosCursorSessionToken"));
/// assert!(!cfg.is_essential("_ga"));
/// assert!(cfg.is_preferred_session_cookie("WorkosCursorSessionToken"));
/// ```
pub fn cursor_auth_config() -> AuthConfig {
    AuthConfig {
        store_filename_prefix: "cursor_auth_".to_owned(),
        log_category: "CursorAuth".to_owned(),
        hosts: CURSOR_COOKIE_HOSTS.map(str::to_owned).to_vec(),
        sign_out_hosts: CURSOR_COOKIE_HOSTS.map(str::to_owned).to_vec(),
        extra_store_keys: Vec::new(),
        preferred_session_cookies: vec![SESSION_COOKIE_NAME_LOWER.to_owned()],
        essential_cookie_names: vec![SESSION_COOKIE_NAME_LOWER.to_owned()],
        essential_cookie_prefixes: Vec::new(),
        account_identity_cookie: None,
        max_attempts: 4,
        retry_delay: AuthConfig::DEFAULT_RETRY_DELAY,
        failure_message: tokenmon_core::tr!(
            "No Cursor session cookie found. Finish signing in until you see the usage dashboard, then click Capture Session."
        ),
    }
}

/// Sign-in window constants and page classifiers for Cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CursorSignIn;

impl CursorSignIn {
    /// Window title.
    pub const TITLE: &'static str = tokenmon_core::tr_noop!("Sign in to Cursor");
    /// Window subtitle.
    pub const SUBTITLE: &'static str = tokenmon_core::tr_noop!(
        "Sign in to your Cursor account. This window finishes on its own once you reach the dashboard."
    );
    /// First page loaded.
    pub const START_URL: &'static str = "https://cursor.com/dashboard/usage";
    /// Delay between reaching the return page and capturing cookies.
    pub const RETURN_DELAY: Duration = Duration::from_millis(800);

    /// Whether `host`/`path` is an identity-provider page (the user is still
    /// signing in): an auth host, or a Cursor-owned host (matched with
    /// `Domain::matches`) whose path contains `/login` or `/signin`. A
    /// look-alike host with a `/login` path is not an auth page.
    ///
    /// # Examples
    ///
    /// ```
    /// use tokenmon_provider_cursor::CursorSignIn;
    /// assert!(CursorSignIn::is_auth_page("github.com", "/session"));
    /// assert!(CursorSignIn::is_auth_page("api.workos.com", "/user_management/authorize"));
    /// assert!(CursorSignIn::is_auth_page("accounts.spacexsi.com", "/sign-in"));
    /// assert!(CursorSignIn::is_auth_page("appleid.apple.com", "/auth/authorize"));
    /// assert!(CursorSignIn::is_auth_page("x.com", "/i/oauth2/authorize"));
    /// assert!(CursorSignIn::is_auth_page("api.twitter.com", "/oauth/authenticate"));
    /// assert!(!CursorSignIn::is_auth_page("api.workos.com.evil.example", "/"));
    /// assert!(CursorSignIn::is_auth_page("cursor.com", "/login"));
    /// assert!(!CursorSignIn::is_auth_page("github.com.evil.example", "/"));
    /// assert!(!CursorSignIn::is_auth_page("cursor.com.evil.example", "/login"));
    /// assert!(!CursorSignIn::is_auth_page("cursor.com", "/dashboard"));
    /// assert!(CursorSignIn::is_auth_page("grok.com", "/"));
    /// assert!(!CursorSignIn::is_auth_page("grok.com", "/dashboard"));
    /// ```
    pub fn is_auth_page(host: &str, path: &str) -> bool {
        !Self::is_return_page(host, path)
            && (Domain::matches(host, &CURSOR_AUTH_HOSTS)
                || Domain::matches(host, &XAI_SIGN_IN_HOSTS)
                || (Domain::matches(host, &CURSOR_COOKIE_HOSTS)
                    && (path.contains("/login") || path.contains("/signin"))))
    }

    /// Whether the page is the post-sign-in return page: a cursor.com host and
    /// a path containing `/dashboard` or `/settings`, or the grok.com dashboard
    /// of The X Subscription.
    pub fn is_return_page(host: &str, path: &str) -> bool {
        let host = host.to_ascii_lowercase();
        ((host == "cursor.com" || host.ends_with(".cursor.com"))
            && (path.contains("/dashboard") || path.contains("/settings")))
            || (host == "grok.com" && path.starts_with("/dashboard"))
    }

    /// `isCursorDomain(d)`: whether a cookie domain belongs to Cursor.
    pub fn is_cursor_domain(domain: &str) -> bool {
        Domain::matches(domain, &CURSOR_COOKIE_HOSTS)
    }

    /// `looksLikeAuthCookie` (moot while the allowlist is configured).
    pub fn looks_like_auth_cookie(name: &str) -> bool {
        let lower = name.to_ascii_lowercase();
        lower == SESSION_COOKIE_NAME_LOWER
            || ["session", "token", "auth", "workos", "cursor"]
                .iter()
                .any(|needle| lower.contains(needle))
    }
}
