//! The WebKitGTK 4.0 engine layer, written directly on the `webkit2gtk` 0.18
//! crate (no `wry`): an ephemeral web context (private mode, nothing reaches
//! the disk), no devtools, the `create` signal for popups, and the cookie
//! manager for cookies (it answers per URL on 4.0, see `visited.rs`).

use std::sync::{Arc, Mutex};

use gtk::prelude::*;
use tokenmon_signin::collector::CookieCollector;
use tokenmon_signin_protocol::CookieItem;
use webkit2gtk::{
    CookieManagerExt, NavigationPolicyDecision, NavigationPolicyDecisionExt, PolicyDecision,
    SettingsExt, URIRequestExt, WebContext, WebView, WebViewExt, WebsiteDataManagerExt,
};

/// What to do with a page's request to open a new window.
pub enum NewWindow {
    /// Refuse it.
    Deny,
    /// Open it in this view.
    Create(WebView),
}

/// Decides on a new window: the URL and the opener view.
pub type NewWindowHandler = Box<dyn Fn(&str, WebView) -> NewWindow>;

/// Receives the cookies once they are read.
pub type CookiesDone = Box<dyn FnOnce(Vec<CookieItem>) + Send>;

/// A web view.
pub struct EngineView(WebView);

/// Builds an ephemeral web view inside `page`. A popup (`related` is its
/// opener) shares the opener's session; any other view gets its own
/// ephemeral context.
pub fn create(
    page: &gtk::Box,
    user_agent: Option<&str>,
    related: Option<WebView>,
    on_new_window: NewWindowHandler,
) -> Result<EngineView, String> {
    let view = match &related {
        Some(opener) => WebView::with_related_view(opener),
        None => WebView::with_context(&WebContext::new_ephemeral()),
    };
    if let Some(settings) = WebViewExt::settings(&view) {
        settings.set_enable_developer_extras(false);
        if let Some(ua) = user_agent {
            settings.set_user_agent(Some(ua));
        }
    }
    view.connect_create(move |opener, action| {
        let url = action
            .clone()
            .request()
            .and_then(|request| request.uri())
            .map(|uri| uri.to_string())?;
        match on_new_window(&url, opener.clone()) {
            NewWindow::Deny => None,
            NewWindow::Create(popup) => Some(popup.upcast()),
        }
    });
    page.pack_start(&view, true, true, 0);
    Ok(EngineView(view))
}

/// The URL a navigation policy decision is about.
pub fn navigation_uri(decision: &PolicyDecision) -> Option<String> {
    let nav = decision.dynamic_cast_ref::<NavigationPolicyDecision>()?;
    let uri = nav.navigation_action()?.request()?.uri()?;
    Some(uri.to_string())
}

impl EngineView {
    /// The underlying WebKit view.
    pub fn webview(&self) -> WebView {
        self.0.clone()
    }

    /// Reads the cookies (`HttpOnly` ones included) that apply to each of
    /// `places`, merged, and hands them to `done` when the last lookup is in.
    pub fn cookies(&self, places: &[String], done: CookiesDone) {
        let manager = self
            .0
            .website_data_manager()
            .and_then(|data| data.cookie_manager());
        let (Some(manager), false) = (manager, places.is_empty()) else {
            done(Vec::new());
            return;
        };
        let collector = Arc::new(Mutex::new(CookieCollector::new(places.len())));
        let done = Arc::new(Mutex::new(Some(done)));
        for place in places {
            let (collector, done) = (Arc::clone(&collector), Arc::clone(&done));
            manager.cookies(place, gtk::gio::Cancellable::NONE, move |result| {
                let items = result.map(convert).unwrap_or_default();
                let merged = collector.lock().expect("collector lock").add(items);
                if let Some(all) = merged
                    && let Some(done) = done.lock().expect("done lock").take()
                {
                    done(all);
                }
            });
        }
    }
}

fn convert(cookies: Vec<soup::Cookie>) -> Vec<CookieItem> {
    cookies
        .into_iter()
        .map(|mut c| CookieItem {
            name: c.name().map(|s| s.to_string()).unwrap_or_default(),
            value: c.value().map(|s| s.to_string()).unwrap_or_default(),
            domain: c.domain().map(|s| s.to_string()).unwrap_or_default(),
            path: c.path().map_or_else(|| "/".to_owned(), |s| s.to_string()),
            secure: c.is_secure(),
            http_only: c.is_http_only(),
            expires_unix: c.expires().map(|mut d| d.to_time_t() as f64),
        })
        .collect()
}
