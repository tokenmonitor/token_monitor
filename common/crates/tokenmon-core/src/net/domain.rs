//! Cookie/host domain matching (spec 01 section 1.1.5).

/// Every host a sign-in with an xAI account passes through.
///
/// Grok and Cursor share one xAI account page. It is served from
/// `accounts.x.ai` and `accounts.spacexsi.com`, offers the Google, Apple,
/// GitHub and X buttons, and finishes by visiting a `/set-cookie` page on each
/// product's `auth.` host, whichever product the sign-in started from. Those
/// include `auth.grokusercontent.com` and `auth.grokipedia.com`, listed in
/// xAI's <https://grok.com/help/troubleshooting/sign-in-domains>. Only the
/// `auth.` host is named there: `grokusercontent.com` serves user-generated
/// content. Refusing any of these hosts leaves the page waiting.
pub const XAI_SIGN_IN_HOSTS: [&str; 14] = [
    "accounts.x.ai",
    "auth.x.ai",
    "accounts.spacexsi.com",
    "auth.spacexsi.com",
    "auth.grok.com",
    "auth.cursor.com",
    "auth.grokusercontent.com",
    "auth.grokipedia.com",
    "accounts.google.com",
    "appleid.apple.com",
    "idmsa.apple.com",
    "github.com",
    "x.com",
    "twitter.com",
];

/// Namespace for [`Domain::matches`].
#[derive(Debug, Clone, Copy)]
pub struct Domain;

impl Domain {
    /// True when `domain` (cookie-style, so possibly `.claude.ai`) equals one of
    /// `hosts` or is a subdomain of it.
    ///
    /// The domain is lowercased and stripped of leading and trailing dots first.
    /// `hosts` are compared as given (providers pass lowercase literals).
    ///
    /// # Examples
    ///
    /// ```
    /// use tokenmon_core::net::Domain;
    ///
    /// assert!(Domain::matches(".Claude.AI.", &["claude.ai"]));
    /// assert!(Domain::matches("api.claude.ai", &["claude.ai"]));
    /// assert!(!Domain::matches("notclaude.ai", &["claude.ai"]));
    /// assert!(!Domain::matches("claude.ai.evil.com", &["claude.ai"]));
    /// ```
    pub fn matches(domain: &str, hosts: &[&str]) -> bool {
        let normalized = domain.to_lowercase();
        let d = normalized.trim_matches('.');
        hosts
            .iter()
            .any(|host| d == *host || d.strip_suffix(host).is_some_and(|rest| rest.ends_with('.')))
    }
}
