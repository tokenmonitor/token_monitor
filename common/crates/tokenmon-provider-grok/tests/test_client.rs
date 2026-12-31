//! Client tests over a fake transport (stubbed HTTP by path; unknown paths
//! answer 404) plus one end-to-end check of the reqwest transport against a
//! local mock server.
#![allow(
    clippy::unwrap_used,
    clippy::assert_is_empty,
    clippy::needless_pass_by_value
)]

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{FIXTURE_A_HEX, clock_at, grpc_web_body, hex, pb_field, reset_token, utc};
use tokenmon_core::{BoxFuture, ProviderError, UsageError};
use tokenmon_provider_grok::client::{
    BILLING_ENDPOINT, GrokEndpoints, GrokUsageClient, HttpMethod, HttpRequest, HttpResponse,
    HttpTransport, LiveGrokFetch, REMAINING_RESETS_ENDPOINT, ReqwestTransport, is_bot_challenge,
};
use tokenmon_provider_grok::poller::{GrokFetch, GrokSavedResetsFetch};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[derive(Default)]
struct FakeTransport {
    routes: Mutex<HashMap<String, Result<HttpResponse, String>>>,
    requests: Mutex<Vec<HttpRequest>>,
    hang: bool,
}

impl FakeTransport {
    fn route(&self, url: &str, response: HttpResponse) {
        self.routes
            .lock()
            .unwrap()
            .insert(url.to_owned(), Ok(response));
    }

    fn fail(&self, url: &str, reason: &str) {
        self.routes
            .lock()
            .unwrap()
            .insert(url.to_owned(), Err(reason.to_owned()));
    }

    fn paths(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .map(|r| r.url.clone())
            .collect()
    }
}

impl HttpTransport for FakeTransport {
    fn send(&self, request: HttpRequest) -> BoxFuture<'_, Result<HttpResponse, String>> {
        Box::pin(async move {
            if self.hang {
                std::future::pending::<()>().await;
            }
            let url = request.url.clone();
            self.requests.lock().unwrap().push(request);
            self.routes
                .lock()
                .unwrap()
                .get(&url)
                .cloned()
                .unwrap_or(Ok(HttpResponse {
                    status: 404,
                    ..HttpResponse::default()
                }))
        })
    }
}

fn resp(status: u16, body: &[u8]) -> HttpResponse {
    HttpResponse {
        status,
        headers: Vec::new(),
        body: body.to_vec(),
    }
}

fn client(transport: &Arc<FakeTransport>, cookie: Option<&str>) -> GrokUsageClient {
    GrokUsageClient::new(
        transport.clone(),
        clock_at(utc(2026, 7, 15, 12, 0)),
        "TokenMon/test",
        cookie.map(str::to_owned),
        Some("me@example.com".to_owned()),
    )
}

fn is_unauthorized(e: &ProviderError) -> bool {
    matches!(e.usage_error(), UsageError::Unauthorized)
}

/// Billing 200 with fixture A gives used 36; no other path is requested.
#[tokio::test]
async fn test_billing_success_requests_only_billing() {
    let t = Arc::new(FakeTransport::default());
    t.route(BILLING_ENDPOINT, resp(200, &hex(FIXTURE_A_HEX)));
    let snapshot = client(&t, Some("sso=a")).fetch_usage().await.unwrap();
    assert!((snapshot.used_percent - 36.0).abs() < 0.01);
    assert_eq!(snapshot.remaining_percent, 100.0 - snapshot.used_percent);
    assert_eq!(snapshot.account_email.as_deref(), Some("me@example.com"));
    assert_eq!(snapshot.products.len(), 2);
    assert_eq!(t.paths(), [BILLING_ENDPOINT]);
}

/// The billing request carries exactly the documented headers and body.
#[tokio::test]
async fn test_billing_request_shape() {
    let t = Arc::new(FakeTransport::default());
    t.route(BILLING_ENDPOINT, resp(200, &hex(FIXTURE_A_HEX)));
    client(&t, Some("sso=a")).fetch_usage().await.unwrap();
    let request = t.requests.lock().unwrap()[0].clone();
    assert_eq!(request.method, HttpMethod::Post);
    assert_eq!(request.body, [0, 0, 0, 0, 0]);
    assert_eq!(request.timeout, Duration::from_secs(15));
    for (name, value) in [
        ("Cookie", "sso=a"),
        ("Content-Type", "application/grpc-web+proto"),
        ("x-grpc-web", "1"),
        ("x-user-agent", "connect-es/2.1.1"),
        ("Accept", "*/*"),
        ("Origin", "https://grok.com"),
        ("Referer", "https://grok.com/?_s=usage"),
        ("User-Agent", "TokenMon/test"),
    ] {
        assert_eq!(request.header(name), Some(value), "{name}");
    }
}

/// No cookie header is `NotSignedIn` before any request.
#[tokio::test]
async fn test_not_signed_in_makes_no_request() {
    let t = Arc::new(FakeTransport::default());
    let err = client(&t, None).fetch_usage().await.unwrap_err();
    assert!(matches!(err, ProviderError::NotSignedIn(_)));
    assert!(t.paths().is_empty());
}

/// Billing 401 is unauthorized and nothing else is requested.
#[tokio::test]
async fn test_billing_unauthorized_is_unauthorized() {
    let t = Arc::new(FakeTransport::default());
    t.route(BILLING_ENDPOINT, resp(401, b""));
    let err = client(&t, Some("sso=a")).fetch_usage().await.unwrap_err();
    assert!(is_unauthorized(&err));
    assert_eq!(t.paths(), [BILLING_ENDPOINT]);
}

/// A trailers-only `grpc-status: 16` reply (empty body) is unauthorized.
#[tokio::test]
async fn test_trailers_only_unauthenticated_is_unauthorized() {
    let t = Arc::new(FakeTransport::default());
    t.route(
        BILLING_ENDPOINT,
        HttpResponse {
            status: 200,
            headers: vec![
                ("grpc-status".into(), "16".into()),
                ("Grpc-Message".into(), "unauthenticated".into()),
            ],
            body: Vec::new(),
        },
    );
    let err = client(&t, Some("sso=a")).fetch_usage().await.unwrap_err();
    assert!(is_unauthorized(&err));
    assert_eq!(t.paths().len(), 1);
}

/// A body trailer with status 16 is unauthorized too.
#[tokio::test]
async fn test_body_trailer_unauthenticated_is_unauthorized() {
    let text = b"grpc-status:16\r\n";
    let mut body = vec![0x80];
    body.extend((text.len() as u32).to_be_bytes());
    body.extend(text);
    let t = Arc::new(FakeTransport::default());
    t.route(BILLING_ENDPOINT, resp(200, &body));
    let err = client(&t, Some("sso=a")).fetch_usage().await.unwrap_err();
    assert!(is_unauthorized(&err));
}

/// A 403 HTML challenge is transient, not unauthorized.
#[tokio::test]
async fn test_billing_challenge_is_transient() {
    let t = Arc::new(FakeTransport::default());
    t.route(
        BILLING_ENDPOINT,
        resp(403, b"  <html>Just a moment...</html>"),
    );
    let err = client(&t, Some("sso=a")).fetch_usage().await.unwrap_err();
    assert!(!is_unauthorized(&err));
    assert!(err.to_string().contains("bot-protection"));
    assert_eq!(t.paths(), [BILLING_ENDPOINT]);
    assert!(is_bot_challenge(&HttpResponse {
        status: 200,
        headers: vec![("CF-Mitigated".into(), "challenge".into())],
        body: Vec::new()
    }));
}

/// A plain 403 (grok.com's JSON anti-bot refusal) is a transient refusal, not
/// a rejected session: three in a row used to delete a valid six-month session.
#[tokio::test]
async fn test_billing_json_403_is_transient() {
    let t = Arc::new(FakeTransport::default());
    t.route(
        BILLING_ENDPOINT,
        resp(
            403,
            br#"{"error":{"code":7,"message":"Request rejected by anti-bot rules."}}"#,
        ),
    );
    let err = client(&t, Some("sso=a")).fetch_usage().await.unwrap_err();
    assert!(!is_unauthorized(&err), "{err}");
    let empty = Arc::new(FakeTransport::default());
    empty.route(BILLING_ENDPOINT, resp(403, b""));
    let err = client(&empty, Some("sso=a"))
        .fetch_usage()
        .await
        .unwrap_err();
    assert!(!is_unauthorized(&err), "{err}");
}

/// A 403 that grok.com marks unauthenticated (body or `grpc-status: 16`)
/// still rejects the session.
#[tokio::test]
async fn test_billing_403_unauthenticated_is_unauthorized() {
    let t = Arc::new(FakeTransport::default());
    t.route(
        BILLING_ENDPOINT,
        resp(
            403,
            br#"{"code":16,"message":"Invalid credentials. [WKE=unauthenticated:bad-credentials]"}"#,
        ),
    );
    let err = client(&t, Some("sso=a")).fetch_usage().await.unwrap_err();
    assert!(is_unauthorized(&err));
    let h = Arc::new(FakeTransport::default());
    h.route(
        BILLING_ENDPOINT,
        HttpResponse {
            status: 403,
            headers: vec![("grpc-status".into(), "16".into())],
            body: Vec::new(),
        },
    );
    let err = client(&h, Some("sso=a")).fetch_usage().await.unwrap_err();
    assert!(is_unauthorized(&err));
}

/// A billing server error is reported without requesting any other path, and
/// never counts against the session.
#[tokio::test]
async fn test_billing_server_error_requests_nothing_else() {
    let t = Arc::new(FakeTransport::default());
    t.route(BILLING_ENDPOINT, resp(500, b"boom"));
    let err = client(&t, Some("sso=a")).fetch_usage().await.unwrap_err();
    assert!(!is_unauthorized(&err));
    assert_eq!(err.to_string(), "Usage request failed (HTTP 500).");
    assert_eq!(t.paths(), [BILLING_ENDPOINT]);
}

/// A transport failure on billing is a Network error.
#[tokio::test]
async fn test_transport_failure_reports_network_error() {
    let t = Arc::new(FakeTransport::default());
    t.fail(BILLING_ENDPOINT, "offline");
    let err = client(&t, Some("sso=a")).fetch_usage().await.unwrap_err();
    assert_eq!(err.to_string(), "Grok network error: offline");
}

/// Cancellation is future drop: a never-responding request can be abandoned
/// without recording anything (Rust equivalent of `CancellationError`).
#[tokio::test(start_paused = true)]
async fn test_cancelled_fetch_is_dropped_future() {
    let t = Arc::new(FakeTransport {
        hang: true,
        ..FakeTransport::default()
    });
    let c = client(&t, Some("sso=a"));
    let result = tokio::time::timeout(Duration::from_secs(5), c.fetch_usage()).await;
    assert!(result.is_err(), "the fetch is still pending when dropped");
    assert!(t.paths().is_empty());
}

/// The reqwest transport sends the billing call to a local mock server and
/// parses the fixture end to end.
#[tokio::test]
async fn test_reqwest_transport_against_mock_server() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/billing"))
        .and(header("x-grpc-web", "1"))
        .and(header("cookie", "sso=a"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header("content-type", "application/grpc-web+proto")
                .set_body_bytes(hex(FIXTURE_A_HEX)),
        )
        .mount(&server)
        .await;
    let transport = Arc::new(ReqwestTransport::new().unwrap());
    let c = GrokUsageClient::new(
        transport,
        clock_at(utc(2026, 7, 15, 12, 0)),
        "TokenMon/test",
        Some("sso=a".to_owned()),
        None,
    )
    .with_endpoints(GrokEndpoints {
        billing: format!("{}/billing", server.uri()),
        ..GrokEndpoints::default()
    });
    let snapshot = c.fetch_usage().await.unwrap();
    assert!((snapshot.used_percent - 36.0).abs() < 0.01);
}

/// An unreachable host is a network error carrying no URL.
#[tokio::test]
async fn test_reqwest_transport_connection_refused() {
    let transport = ReqwestTransport::new().unwrap();
    let err = transport
        .send(HttpRequest {
            method: HttpMethod::Get,
            url: "http://127.0.0.1:1/".to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout: Duration::from_secs(2),
        })
        .await
        .unwrap_err();
    assert!(!err.contains("127.0.0.1"));
}

/// `testFetchSavedResetsCountsUnexpiredTokens`: expired tokens are left out;
/// the count and soonest expiry come from the rest, and only the resets path
/// is requested.
#[tokio::test]
async fn test_fetch_saved_resets_counts_unexpired_tokens() {
    let t = Arc::new(FakeTransport::default());
    let message = [
        pb_field(10, &reset_token("tok_a", 1_800_000_000)),
        pb_field(10, &reset_token("tok_old", 1_790_000_000)),
    ]
    .concat();
    t.route(
        REMAINING_RESETS_ENDPOINT,
        resp(200, &grpc_web_body(&message, 0)),
    );
    let now = chrono::DateTime::from_timestamp(1_795_000_000, 0).unwrap();
    let client = GrokUsageClient::new(
        t.clone(),
        clock_at(now),
        "TokenMon/test",
        Some("sso=a".to_owned()),
        None,
    );
    let resets = client.fetch_saved_resets().await.unwrap().unwrap();
    assert_eq!(resets.count(), 1);
    assert_eq!(resets.next_expiry().unwrap().timestamp(), 1_800_000_000);
    assert_eq!(t.paths(), [REMAINING_RESETS_ENDPOINT]);
}

/// `testFetchSavedResetsChallengeIsNotUnauthorized`: a Cloudflare challenge on
/// the resets path is an error the poller ignores, not a rejected session.
#[tokio::test]
async fn test_fetch_saved_resets_challenge_is_not_unauthorized() {
    let t = Arc::new(FakeTransport::default());
    t.route(
        REMAINING_RESETS_ENDPOINT,
        resp(403, b"<html><title>Just a moment...</title></html>"),
    );
    let err = client(&t, Some("sso=a"))
        .fetch_saved_resets()
        .await
        .unwrap_err();
    assert!(!is_unauthorized(&err));
}

/// Without a cookie header no saved-resets request is made.
#[tokio::test]
async fn test_fetch_saved_resets_needs_sign_in() {
    let t = Arc::new(FakeTransport::default());
    let err = client(&t, None).fetch_saved_resets().await.unwrap_err();
    assert!(matches!(err, ProviderError::NotSignedIn(_)));
    assert!(t.paths().is_empty());
}

/// The poller's fetches send the cookie header and user agent they are given,
/// for usage and for saved resets.
#[tokio::test]
async fn test_live_fetch_sends_the_given_session() {
    let t = Arc::new(FakeTransport::default());
    t.route(BILLING_ENDPOINT, resp(200, &hex(FIXTURE_A_HEX)));
    let live = LiveGrokFetch::new(
        t.clone(),
        clock_at(utc(2026, 7, 15, 12, 0)),
        "TokenMon/test".to_owned(),
    );
    let snapshot = GrokFetch::fetch(&live, "sso=a".to_owned(), Some("me@example.com".to_owned()))
        .await
        .unwrap();
    assert_eq!(snapshot.account_email.as_deref(), Some("me@example.com"));
    // The resets path answers 404 here, so only the request is checked.
    let _ = GrokSavedResetsFetch::fetch(&live, "sso=a".to_owned()).await;
    assert_eq!(t.paths(), [BILLING_ENDPOINT, REMAINING_RESETS_ENDPOINT]);
    for request in t.requests.lock().unwrap().iter() {
        assert_eq!(request.header("Cookie"), Some("sso=a"));
        assert_eq!(request.header("User-Agent"), Some("TokenMon/test"));
    }
}
