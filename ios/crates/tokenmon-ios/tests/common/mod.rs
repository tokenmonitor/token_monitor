//! Fakes and drivers shared by the bridge tests: an in-memory Keychain, canned
//! usage and a sign-in window that answers every effect.

#![allow(dead_code)] // each test file uses its own part

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, TimeZone as _, Utc};
use tempfile::TempDir;
use tokenmon_core::usage::Calendar;
use tokenmon_core::{BoxFuture, Clock, ProviderError, ProviderErrorContext, SystemClock};
use tokenmon_ios::snapshot::{PlanFigures, Snapshot};
use tokenmon_ios::{
    Cookie, Fetchers, Plan, PlanState, SecretStorage, SignIn, SignInEffect, SignInEvent,
    SignInTimer, StorageError, TokenMon,
};
use tokenmon_provider_chatgpt::client::Fetch;
use tokenmon_provider_chatgpt::{AccessTokenCache, UsageResponse, UsageWindow};
use tokenmon_provider_claude::{ClaudeUsageResponse, ClaudeUsageWindow};
use tokenmon_provider_grok::models::{ProductUsage, WeeklyUsageSnapshot};
use tokenmon_provider_grok::poller::GrokFetch;
use tokenmon_provider_openrouter::{
    CostEstimator, Endpoint, EndpointFetcher, OpenRouterUsageClient,
};
use tokenmon_viewmodel::panels::common::PanelContext;

/// A secret value that must never leave the Keychain.
pub const SECRET: &str = "fixture-session-value";

/// The Keychain item held in memory, with a switch that refuses writes.
#[derive(Default)]
pub struct FakeKeychain {
    item: Mutex<Option<Vec<u8>>>,
    /// Every save fails while set.
    pub refuse_writes: AtomicBool,
}

impl FakeKeychain {
    /// The stored item as text.
    pub fn text(&self) -> String {
        let item = self.item.lock().unwrap_or_else(PoisonError::into_inner);
        String::from_utf8_lossy(item.as_deref().unwrap_or_default()).into_owned()
    }
}

impl SecretStorage for FakeKeychain {
    fn load(&self) -> Result<Option<Vec<u8>>, StorageError> {
        let item = self.item.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(item.clone())
    }

    fn save(&self, data: Vec<u8>) -> Result<(), StorageError> {
        if self.refuse_writes.load(Ordering::SeqCst) {
            return Err(StorageError::Refused { status: -34018 });
        }
        *self.item.lock().unwrap_or_else(PoisonError::into_inner) = Some(data);
        Ok(())
    }
}

/// When the canned windows reset.
pub fn reset_at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2030, 1, 4, 9, 0, 0)
        .single()
        .expect("a valid date")
}

/// The reset words the desktop draws under a window that ends at
/// [`reset_at`], with this share of it used.
pub fn desktop_caption(used_percent: f64) -> Option<String> {
    let ctx = PanelContext {
        now: SystemClock.now(),
        calendar: Calendar::local(&SystemClock),
    };
    ctx.limit_reset_caption(Some(reset_at()), used_percent)
}

fn claude_window(used_percent: f64) -> ClaudeUsageWindow {
    ClaudeUsageWindow {
        used_percent,
        resets_at: Some(reset_at()),
        scope_name: None,
    }
}

fn chatgpt_window(used_percent: f64, window_seconds: i64) -> UsageWindow {
    UsageWindow {
        used_percent,
        resets_at: Some(reset_at()),
        window_seconds: Some(window_seconds),
    }
}

struct FakeGrok;

impl GrokFetch for FakeGrok {
    fn fetch(
        &self,
        _cookie_header: String,
        _account_email: Option<String>,
    ) -> BoxFuture<'_, Result<WeeklyUsageSnapshot, ProviderError>> {
        Box::pin(async {
            let mut snapshot = WeeklyUsageSnapshot::new(Utc::now(), 48.0);
            snapshot.resets_at = Some(reset_at());
            snapshot.products = vec![
                ProductUsage::new("build", "Grok Build", 14.0),
                ProductUsage::new("chat", "Chat", 21.0),
                ProductUsage::new("voice", "Voice", 0.0),
            ];
            Ok(snapshot)
        })
    }
}

/// The `OpenRouter` endpoints: a key limited to $100 a week with $25 used, or
/// a refusal.
#[derive(Debug, Default)]
pub struct FakeRouter {
    /// Every request is refused.
    pub refuse: bool,
    /// Dollars used of the limit, if not 25.
    pub used: Option<u32>,
}

impl EndpointFetcher for FakeRouter {
    fn fetch(&self, endpoint: Endpoint) -> BoxFuture<'_, Result<Vec<u8>, ProviderError>> {
        let refused = self.refuse;
        let used = self.used.unwrap_or(25);
        Box::pin(async move {
            if refused {
                return Err(ProviderError::Unauthorized(
                    ProviderErrorContext::OpenRouter,
                ));
            }
            Ok(match endpoint {
                Endpoint::Key => format!(
                    r#"{{"data":{{"usage":{used},"usage_daily":1.25,"limit":100,
                    "limit_remaining":{},"limit_reset":"weekly","is_management_key":false}}}}"#,
                    100 - used
                )
                .into_bytes(),
                Endpoint::Credits => br#"{"data":{"total_credits":0,"total_usage":0}}"#.to_vec(),
                Endpoint::Activity => br#"{"data":[]}"#.to_vec(),
            })
        })
    }
}

/// A client over `fetcher` that estimates no prices.
pub fn router_client(fetcher: Arc<dyn EndpointFetcher>) -> OpenRouterUsageClient {
    OpenRouterUsageClient::new(fetcher, Arc::new(NoEstimate))
}

#[derive(Debug)]
struct NoEstimate;

impl CostEstimator for NoEstimate {
    fn estimate(&self, _: &str, _: i64, _: i64) -> Option<f64> {
        None
    }
}

/// Usage that answers at once: Claude 42% and 62%, ChatGPT 8% and 24%, Grok
/// 48% split between two products.
pub fn fetchers() -> Fetchers {
    Fetchers {
        claude: Arc::new(|_| {
            Box::pin(async {
                let response = ClaudeUsageResponse {
                    five_hour: Some(claude_window(42.0)),
                    seven_day: Some(claude_window(62.0)),
                    saved_resets: None,
                };
                Ok((response, Utc::now()))
            })
        }),
        chatgpt: Arc::new(|_, _| {
            Box::pin(async {
                Ok(Fetch {
                    response: UsageResponse {
                        plan_name: Some("plus".to_owned()),
                        allowed: true,
                        limit_reached: false,
                        primary: Some(chatgpt_window(8.0, 18_000)),
                        secondary: Some(chatgpt_window(24.0, 604_800)),
                        saved_resets: None,
                    },
                    fetched_at: Utc::now(),
                    set_cookie_headers: Vec::new(),
                })
            })
        }),
        chatgpt_tokens: Arc::new(AccessTokenCache::new()),
        grok: Arc::new(FakeGrok),
        openrouter: Arc::new(|_| Ok(router_client(Arc::new(FakeRouter::default())))),
    }
}

/// The app's folder, the widget's folder and the Keychain of one iPhone.
#[derive(Default)]
pub struct Phone {
    /// The app's own folder.
    pub data: Option<TempDir>,
    /// The folder the widget reads.
    pub widget: Option<TempDir>,
    /// The Keychain.
    pub keychain: Arc<FakeKeychain>,
}

impl Phone {
    /// An iPhone with nothing on it.
    pub fn new() -> Self {
        Self {
            data: Some(tempfile::tempdir().expect("a temporary folder")),
            widget: Some(tempfile::tempdir().expect("a temporary folder")),
            keychain: Arc::default(),
        }
    }

    /// The widget's folder.
    pub fn widget_dir(&self) -> &std::path::Path {
        self.widget.as_ref().expect("made by new").path()
    }

    /// Starts the app.
    pub fn open(&self) -> Arc<TokenMon> {
        self.open_with(fetchers())
    }

    /// Starts the app with this network side.
    pub fn open_with(&self, fetchers: Fetchers) -> Arc<TokenMon> {
        self.open_at(&(Arc::new(SystemClock) as Arc<dyn Clock>), fetchers)
    }

    /// Starts the app with this clock and network side.
    pub fn open_at(&self, clock: &Arc<dyn Clock>, fetchers: Fetchers) -> Arc<TokenMon> {
        TokenMon::with_fetchers(
            self.data.as_ref().expect("made by new").path(),
            self.widget_dir(),
            Arc::clone(&self.keychain) as Arc<dyn SecretStorage>,
            clock,
            fetchers,
        )
        .expect("the runtime starts")
    }
}

fn cookie(name: &str, value: &str, domain: &str) -> Cookie {
    Cookie {
        name: name.to_owned(),
        value: value.to_owned(),
        domain: domain.to_owned(),
        path: "/".to_owned(),
        http_only: true,
        secure: true,
        expires_unix: None,
    }
}

/// The cookies a signed-in window of `plan` holds.
pub fn session_cookies(plan: Plan) -> Vec<Cookie> {
    match plan {
        Plan::Claude => vec![
            cookie("sessionKey", SECRET, ".claude.ai"),
            cookie("lastActiveOrg", "fixture-org", ".claude.ai"),
        ],
        Plan::ChatGpt => vec![cookie(
            "__Secure-next-auth.session-token",
            SECRET,
            ".chatgpt.com",
        )],
        Plan::Grok => vec![cookie("sso", SECRET, ".grok.com")],
    }
}

/// Runs a sign-in to its end: loads an identity provider page, returns to the
/// provider and answers every effect. Returns the effects in order.
pub fn sign_in(window: &SignIn, plan: Plan) -> Vec<SignInEffect> {
    sign_in_with(window, plan, &session_cookies(plan))
}

/// Claude's session cookies, naming `organization` as the account, if any.
pub fn claude_cookies(organization: Option<&str>) -> Vec<Cookie> {
    let mut cookies = session_cookies(Plan::Claude);
    cookies.retain(|c| c.name != "lastActiveOrg");
    cookies.extend(organization.map(|o| cookie("lastActiveOrg", o, ".claude.ai")));
    cookies
}

/// [`sign_in`] with the window holding these cookies.
pub fn sign_in_with(window: &SignIn, plan: Plan, cookies: &[Cookie]) -> Vec<SignInEffect> {
    let loaded = |url: &str| SignInEvent::Loaded {
        popup: false,
        url: url.to_owned(),
    };
    let (identity, back) = match plan {
        Plan::Claude | Plan::ChatGpt => ("https://accounts.google.com/signin", window.start_url()),
        Plan::Grok => (
            "https://accounts.x.ai/sign-in",
            "https://grok.com/".to_owned(),
        ),
    };
    let mut events = VecDeque::from([SignInEvent::Opened, loaded(identity), loaded(&back)]);
    let mut seen = Vec::new();
    // Bounded: a failed capture is retried once and then waits for the user.
    for _ in 0..40 {
        let Some(event) = events.pop_front() else {
            break;
        };
        for effect in window.handle(event) {
            match &effect {
                SignInEffect::StartTimer { timer, .. }
                    if !matches!(timer, SignInTimer::StatusHint | SignInTimer::ConfirmDismiss) =>
                {
                    events.push_back(SignInEvent::TimerFired { timer: *timer });
                }
                SignInEffect::ReadCookies => events.push_back(SignInEvent::CookiesRead {
                    cookies: cookies.to_vec(),
                }),
                _ => {}
            }
            seen.push(effect);
        }
    }
    seen
}

/// What the widget file holds for `plan`.
pub fn figures_of(written: &Snapshot, plan: Plan) -> &PlanFigures {
    written
        .plans
        .iter()
        .find(|figures| figures.plan == plan.provider().as_str())
        .expect("every plan is written")
}

/// The state of `plan` among `plans`.
pub fn state_of(plans: &[PlanState], plan: Plan) -> &PlanState {
    plans
        .iter()
        .find(|s| s.plan == plan)
        .expect("every plan is listed")
}
