//! What each provider's sign-in needs, for every TokenMon app: the cookie
//! session rules ([`auth_config_of`]) and the sign-in window
//! ([`sign_in_config`]). It opens no window and stores nothing.

use std::sync::Arc;
use std::time::Duration;

use tokenmon_core::net::Domain;
use tokenmon_core::{AuthConfig, ProviderId};
use tokenmon_platform::webauth::gate::{AuthHostFn, ReturnPageFn};
use tokenmon_platform::webauth::{CapturePolicy, SignInConfig};
use url::Url;

/// The sign-in window slug of a provider: the key `WebAuthHost::sign_out` and
/// the window registry use. Grokbot signs in through Cursor.
pub fn slug(provider: ProviderId) -> &'static str {
    provider.sign_in_provider().as_str()
}

/// The cookie-session config of a provider (`None` for key-based OpenRouter and
/// for Grokbot, which uses Cursor's).
pub fn auth_config_of(provider: ProviderId) -> Option<AuthConfig> {
    match provider {
        ProviderId::Grok => Some(tokenmon_provider_grok::auth::auth_config()),
        ProviderId::Cursor => Some(tokenmon_provider_cursor::auth::cursor_auth_config()),
        ProviderId::Claude => Some(tokenmon_provider_claude::auth::claude_auth_config()),
        ProviderId::ChatGpt => Some(tokenmon_provider_chatgpt::auth::chatgpt_auth_config()),
        ProviderId::OpenCode => Some(tokenmon_provider_opencode::auth::auth_config()),
        ProviderId::Overview
        | ProviderId::GrokAll
        | ProviderId::OpenRouter
        | ProviderId::Grokbot
        | ProviderId::Gemini => None,
    }
}

fn host_and_path(url: &Url) -> (String, String) {
    (
        url.host_str().unwrap_or_default().to_lowercase(),
        url.path().to_owned(),
    )
}

fn domain_predicate(config: &AuthConfig) -> impl Fn(&str) -> bool + Send + Sync + use<> {
    let hosts = config.hosts.clone();
    move |domain| {
        let hosts: Vec<&str> = hosts.iter().map(String::as_str).collect();
        Domain::matches(domain, &hosts)
    }
}

/// The sign-in window configuration of `provider`, or `None` when it has no
/// window (OpenRouter takes an API key instead).
///
/// Grokbot opens Cursor's window. Grok accepts both `sso` and `sso-rw`
/// (through its [`AuthConfig`] allowlist).
pub fn sign_in_config(provider: ProviderId) -> Option<SignInConfig> {
    let target = provider.sign_in_provider();
    let auth = auth_config_of(target)?;
    let mut policy;
    let (title, subtitle, start_url, delay): (&str, &str, &str, Duration);
    let is_auth_host: AuthHostFn;
    let is_return: ReturnPageFn;
    match target {
        ProviderId::Grok => {
            use tokenmon_provider_grok::auth as g;
            policy = CapturePolicy::new(auth.clone(), Arc::new(g::is_grok_domain));
            (title, subtitle, start_url, delay) = (
                g::SIGN_IN_TITLE,
                g::SIGN_IN_SUBTITLE,
                g::SIGN_IN_START_URL,
                g::RETURN_DELAY,
            );
            is_auth_host = Arc::new(|host, _| g::is_auth_host(host));
            is_return = Arc::new(|url| g::is_return_page(url.as_str()));
        }
        ProviderId::Cursor => {
            use tokenmon_provider_cursor::auth::CursorSignIn as c;
            policy = CapturePolicy::new(auth.clone(), Arc::new(c::is_cursor_domain));
            policy.looks_like_auth_cookie = Arc::new(c::looks_like_auth_cookie);
            (title, subtitle, start_url, delay) =
                (c::TITLE, c::SUBTITLE, c::START_URL, c::RETURN_DELAY);
            is_auth_host = Arc::new(c::is_auth_page);
            is_return = Arc::new(|url| {
                let (h, p) = host_and_path(url);
                c::is_return_page(&h, &p)
            });
        }
        ProviderId::Claude => {
            use tokenmon_provider_claude::auth as a;
            policy = CapturePolicy::new(auth.clone(), Arc::new(domain_predicate(&auth)));
            (title, subtitle, start_url, delay) = (
                a::SIGN_IN_TITLE,
                a::SIGN_IN_SUBTITLE,
                a::SIGN_IN_START_URL,
                Duration::from_millis(800),
            );
            is_auth_host = Arc::new(a::is_auth_host);
            is_return = Arc::new(|url| {
                let (h, p) = host_and_path(url);
                a::is_return_page(&h, &p)
            });
        }
        ProviderId::ChatGpt => {
            use tokenmon_provider_chatgpt::auth::{self as a, ChatGptSignIn as c};
            policy = CapturePolicy::new(auth.clone(), Arc::new(domain_predicate(&auth)));
            policy.looks_like_auth_cookie = Arc::new(a::looks_like_auth_cookie);
            (title, subtitle, start_url, delay) = (
                c::TITLE,
                c::SUBTITLE,
                c::START_URL,
                Duration::from_millis(800),
            );
            is_auth_host = Arc::new(a::is_auth_host);
            is_return = Arc::new(|url| {
                let (h, p) = host_and_path(url);
                a::is_return_page(&h, &p)
            });
        }
        ProviderId::OpenCode => {
            use tokenmon_provider_opencode::auth as a;
            policy = CapturePolicy::new(auth.clone(), Arc::new(domain_predicate(&auth)));
            policy.looks_like_auth_cookie = Arc::new(a::looks_like_auth_cookie);
            (title, subtitle, start_url, delay) = (
                tokenmon_core::tr_noop!("Sign in to OpenCode"),
                tokenmon_core::tr_noop!(
                    "Sign in to the OpenCode console. This window finishes on its own once you reach your workspace."
                ),
                a::START_URL,
                a::CAPTURE_RETRY_DELAY,
            );
            is_auth_host = Arc::new(a::is_auth_host);
            is_return = Arc::new(|url| {
                let (h, p) = host_and_path(url);
                a::is_return_page(&h, &p)
            });
        }
        _ => return None,
    }
    Some(SignInConfig {
        provider_slug: slug(provider).to_owned(),
        title: tokenmon_core::i18n::tr(title).into_owned(),
        subtitle: tokenmon_core::i18n::tr(subtitle).into_owned(),
        start_url: start_url.to_owned(),
        return_delay: delay,
        is_auth_host,
        is_return_page: is_return,
        policy,
    })
}
