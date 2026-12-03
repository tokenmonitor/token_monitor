//! The WebKitGTK 4.1 engine layer: `wry` builds the web view (ephemeral
//! store through `with_incognito`, devtools off) and reads the cookies.

use gtk::prelude::*;
use tokenmon_signin_protocol::CookieItem;
use webkit2gtk::{
    NavigationPolicyDecision, NavigationPolicyDecisionExt, PolicyDecision, URIRequestExt,
};
use wry::{
    NewWindowResponse, WebView as WryView, WebViewBuilder, WebViewBuilderExtUnix, WebViewExtUnix,
};

/// What to do with a page's request to open a new window.
pub enum NewWindow {
    /// Refuse it.
    Deny,
    /// Open it in this view.
    Create(webkit2gtk::WebView),
}

/// Decides on a new window: the URL and the opener view.
pub type NewWindowHandler = Box<dyn Fn(&str, webkit2gtk::WebView) -> NewWindow>;

/// Receives the cookies once they are read.
pub type CookiesDone = Box<dyn FnOnce(Vec<CookieItem>) + Send>;

/// A web view with its engine objects.
pub struct EngineView(WryView);

/// Builds an ephemeral web view inside `page`, related to `related` when it is
/// a popup (sharing its session).
pub fn create(
    page: &gtk::Box,
    user_agent: Option<&str>,
    related: Option<webkit2gtk::WebView>,
    on_new_window: NewWindowHandler,
) -> Result<EngineView, String> {
    let mut builder = WebViewBuilder::new()
        .with_incognito(true)
        .with_devtools(false)
        .with_new_window_req_handler(move |url, features| {
            match on_new_window(&url, features.opener.webview) {
                NewWindow::Deny => NewWindowResponse::Deny,
                NewWindow::Create(webview) => NewWindowResponse::Create { webview },
            }
        });
    if let Some(ua) = user_agent {
        builder = builder.with_user_agent(ua);
    }
    if let Some(related) = related {
        builder = builder.with_related_view(related);
    }
    builder
        .build_gtk(page)
        .map(EngineView)
        .map_err(|e| e.to_string())
}

/// The URL a navigation policy decision is about.
pub fn navigation_uri(decision: &PolicyDecision) -> Option<String> {
    let nav = decision.dynamic_cast_ref::<NavigationPolicyDecision>()?;
    let uri = nav.navigation_action()?.request()?.uri()?;
    Some(uri.to_string())
}

impl EngineView {
    /// The underlying WebKit view.
    pub fn webview(&self) -> webkit2gtk::WebView {
        self.0.webview()
    }

    /// Reads every cookie of the session (`HttpOnly` ones included). WebKitGTK
    /// 4.1 can list them all, so `places` is not needed.
    pub fn cookies(&self, _places: &[String], done: CookiesDone) {
        let items = match self.0.cookies() {
            Ok(cookies) => cookies
                .iter()
                .map(|c| CookieItem {
                    name: c.name().to_owned(),
                    value: c.value().to_owned(),
                    domain: c.domain().unwrap_or_default().to_owned(),
                    path: c.path().unwrap_or("/").to_owned(),
                    secure: c.secure().unwrap_or(false),
                    http_only: c.http_only().unwrap_or(false),
                    expires_unix: c.expires_datetime().map(|t| t.unix_timestamp() as f64),
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        done(items);
    }
}
