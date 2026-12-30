//! Sign-in: one [`SignInConfig`] per provider and the delegate that adopts a
//! captured session (spec 04 section 4, spec 01 section 6.3).

use std::sync::Arc;

use tokenmon_core::{CapturedSession, ProviderAuthSession, ProviderId};
use tokenmon_platform::secrets::SecretStoreError;
use tokenmon_platform::webauth::{CapturedCookies, SignInDelegate, WebAuthError, WebAuthHost};
use url::Url;

use crate::sessions::{Sessions, slug};

pub use tokenmon_signin_config::sign_in_config;

/// Where to get the WebView2 runtime the sign-in window needs (https only).
pub const WEBVIEW2_DOWNLOAD_URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

/// What the user is told when the sign-in window could not open.
///
/// ```
/// use tokenmon_app::signin::{sign_in_failure_message, WEBVIEW2_DOWNLOAD_URL};
/// use tokenmon_platform::webauth::WebAuthError;
/// let m = sign_in_failure_message(&WebAuthError::BrowserUnavailable("x".into()));
/// assert!(m.contains(WEBVIEW2_DOWNLOAD_URL));
/// ```
pub fn sign_in_failure_message(error: &WebAuthError) -> String {
    match error {
        WebAuthError::BrowserUnavailable(_) => tokenmon_core::tr!(
            "Sign-in could not open: the Microsoft Edge WebView2 Runtime is missing or failed to start. Install it from {} and try again.",
            WEBVIEW2_DOWNLOAD_URL
        ),
        WebAuthError::Unsupported => tokenmon_core::tr!("Sign-in is not available on this system."),
        WebAuthError::InvalidConfig(detail) => {
            tokenmon_core::tr!(
                "Sign-in could not open: invalid sign-in configuration ({}).",
                detail
            )
        }
    }
}

/// Called on the UI side after a sign-in finished (refresh pollers, update
/// panels). Receives the provider whose window was opened.
pub type SignInCompleted = Arc<dyn Fn(ProviderId) + Send + Sync>;

/// Adopts what the sign-in window captured into the provider's session and
/// reports completion.
struct SessionDelegate {
    provider: ProviderId,
    session: Arc<dyn ProviderAuthSession>,
    on_completed: SignInCompleted,
}

impl SignInDelegate for SessionDelegate {
    fn on_returned(&self, url: &str) {
        // OpenCode remembers the workspace id of the page the user landed on.
        if self.provider == ProviderId::OpenCode
            && let Ok(parsed) = Url::parse(url)
            && let Some(id) =
                tokenmon_provider_opencode::auth::workspace_id_on_return(parsed.path())
        {
            self.session.set_workspace_id(&id);
        }
    }

    fn adopt(&self, captured: CapturedCookies) -> Result<Option<String>, String> {
        let email = captured.email.clone();
        self.session
            .adopt(&CapturedSession {
                cookie_header: captured.cookie_header,
                email: email.clone(),
            })
            .map_err(|e| SecretStoreError::classify(&e).to_string())?;
        Ok(email)
    }

    fn on_complete(&self) {
        (self.on_completed)(self.provider);
    }
}

/// Opens and closes sign-in for every provider.
pub struct SignInService {
    host: Arc<dyn WebAuthHost>,
    sessions: Arc<Sessions>,
    on_completed: SignInCompleted,
}

impl SignInService {
    /// A service over `host`; `on_completed` runs after each successful sign-in.
    pub fn new(
        host: Arc<dyn WebAuthHost>,
        sessions: Arc<Sessions>,
        on_completed: SignInCompleted,
    ) -> Self {
        Self {
            host,
            sessions,
            on_completed,
        }
    }

    /// Opens `provider`'s sign-in window (Grokbot opens Cursor's). The
    /// completion callback receives the provider whose window it was.
    ///
    /// # Errors
    /// `InvalidConfig` for a provider without a window; the host's error when
    /// the embedded browser is unavailable.
    pub fn start(&self, provider: ProviderId) -> Result<(), WebAuthError> {
        let target = provider.sign_in_provider();
        let (Some(config), Some(session)) =
            (sign_in_config(target), self.sessions.cookie_session(target))
        else {
            return Err(WebAuthError::InvalidConfig(format!(
                "{provider} has no sign-in window"
            )));
        };
        let delegate = Arc::new(SessionDelegate {
            provider: target,
            session,
            on_completed: Arc::clone(&self.on_completed),
        });
        match self.host.open(config, delegate) {
            Ok(()) => {
                self.sessions.set_sign_in_error(provider, None);
                Ok(())
            }
            Err(e) => {
                tracing::warn!(error = %e, %provider, "sign-in could not open");
                self.sessions
                    .set_sign_in_error(provider, Some(sign_in_failure_message(&e)));
                Err(e)
            }
        }
    }

    /// Signs `provider` out: the session forgets its credentials (firing the
    /// sign-out event) and the browser profile is cleared.
    pub fn sign_out(&self, provider: ProviderId) {
        self.sessions.set_sign_in_error(provider, None);
        if let Some(session) = self.sessions.cookie_session(provider) {
            session.sign_out();
        } else if provider == ProviderId::OpenRouter {
            self.sessions.openrouter.sign_out();
        }
        self.host.sign_out(slug(provider));
    }
}
