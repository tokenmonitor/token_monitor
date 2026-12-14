//! The transport's request checks and bearer token, without a socket.

use http::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use tokenmon_mcp::server::{BearerToken, MCP_PATH, Policy, Rejection, TokenError, admit};

const PORT: u16 = 47_000;

fn token() -> BearerToken {
    BearerToken::parse(&"t".repeat(64)).expect("a valid token")
}

fn policy() -> Policy {
    Policy {
        port: PORT,
        token: token(),
    }
}

/// Headers of a request that passes every check.
fn good() -> HeaderMap {
    let mut h = HeaderMap::new();
    h.insert(HOST, HeaderValue::from_static("127.0.0.1:47000"));
    h.insert(
        AUTHORIZATION,
        HeaderValue::from_str(&format!("Bearer {}", "t".repeat(64))).expect("ascii"),
    );
    h.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    h
}

fn with(name: &'static str, value: &'static str) -> HeaderMap {
    let mut h = good();
    h.insert(name, HeaderValue::from_static(value));
    h
}

fn check(h: &HeaderMap) -> Result<(), Rejection> {
    admit(&Method::POST, MCP_PATH, h, &policy())
}

/// A loopback POST with the token and a JSON body is admitted, with either
/// loopback host spelling, a same-origin Origin and a charset parameter.
#[test]
fn a_good_request_is_admitted() {
    assert_eq!(check(&good()), Ok(()));
    assert_eq!(check(&with("host", "localhost:47000")), Ok(()));
    assert_eq!(check(&with("host", "LOCALHOST:47000")), Ok(()));
    assert_eq!(check(&with("origin", "http://localhost:47000")), Ok(()));
    assert_eq!(
        check(&with("content-type", "application/json; charset=utf-8")),
        Ok(())
    );
    assert_eq!(check(&with("mcp-protocol-version", "2025-06-18")), Ok(()));
}

/// A foreign or missing Host, a wrong port, or a foreign Origin is refused
/// (DNS rebinding guard).
#[test]
fn foreign_hosts_and_origins_are_refused() {
    for (name, value) in [
        ("host", "evil.example:47000"),
        ("host", "127.0.0.1:80"),
        ("host", "127.0.0.1"),
        ("host", "0.0.0.0:47000"),
        ("origin", "http://evil.example"),
        ("origin", "https://127.0.0.1:47000"),
        ("origin", "http://127.0.0.1:47001"),
        ("origin", "null"),
    ] {
        assert_eq!(
            check(&with(name, value)),
            Err(Rejection::ForeignHost),
            "{name}: {value}"
        );
    }
    let mut no_host = good();
    no_host.remove(HOST);
    assert_eq!(check(&no_host), Err(Rejection::ForeignHost));
}

/// The host check runs before the token check, so a rebinding page learns
/// nothing about the token.
#[test]
fn the_host_check_comes_first() {
    let mut h = with("origin", "http://evil.example");
    h.remove(AUTHORIZATION);
    assert_eq!(check(&h), Err(Rejection::ForeignHost));
}

/// Any other path is not found.
#[test]
fn other_paths_are_not_found() {
    for path in ["/", "/mcp/", "/MCP", "/sse"] {
        assert_eq!(
            admit(&Method::POST, path, &good(), &policy()),
            Err(Rejection::NotFound)
        );
    }
}

/// A missing, wrong, truncated or differently-schemed token is unauthorized.
#[test]
fn bad_tokens_are_unauthorized() {
    let wrong = format!("Bearer {}", "u".repeat(64));
    let short = format!("Bearer {}", "t".repeat(63));
    let basic = format!("Basic {}", "t".repeat(64));
    for value in [wrong, short, basic, "Bearer ".to_owned()] {
        let mut h = good();
        h.insert(AUTHORIZATION, HeaderValue::from_str(&value).expect("ascii"));
        assert_eq!(check(&h), Err(Rejection::Unauthorized), "{value}");
    }
    let mut h = good();
    h.remove(AUTHORIZATION);
    assert_eq!(check(&h), Err(Rejection::Unauthorized));
}

/// Methods other than POST are refused after authentication.
#[test]
fn only_post_is_allowed() {
    for m in [Method::GET, Method::DELETE, Method::OPTIONS, Method::PUT] {
        assert_eq!(
            admit(&m, MCP_PATH, &good(), &policy()),
            Err(Rejection::MethodNotAllowed)
        );
    }
}

/// A non-JSON or missing content type is refused.
#[test]
fn non_json_bodies_are_refused() {
    assert_eq!(
        check(&with("content-type", "text/plain")),
        Err(Rejection::UnsupportedMediaType)
    );
    let mut h = good();
    h.remove(CONTENT_TYPE);
    assert_eq!(check(&h), Err(Rejection::UnsupportedMediaType));
}

/// An unsupported protocol version header is a bad request.
#[test]
fn unsupported_protocol_versions_are_refused() {
    assert_eq!(
        check(&with("mcp-protocol-version", "2024-11-05")),
        Err(Rejection::BadProtocolVersion)
    );
}

/// Each rejection maps to its HTTP status.
#[test]
fn rejections_map_to_statuses() {
    for (r, s) in [
        (Rejection::ForeignHost, StatusCode::FORBIDDEN),
        (Rejection::NotFound, StatusCode::NOT_FOUND),
        (Rejection::Unauthorized, StatusCode::UNAUTHORIZED),
        (Rejection::MethodNotAllowed, StatusCode::METHOD_NOT_ALLOWED),
        (
            Rejection::UnsupportedMediaType,
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
        ),
        (Rejection::BadProtocolVersion, StatusCode::BAD_REQUEST),
        (Rejection::TooLarge, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        assert_eq!(r.status(), s);
    }
}

/// Generated tokens are 64 lowercase hex characters, differ each time and
/// parse back.
#[test]
fn generated_tokens_are_random_hex() {
    let a = BearerToken::generate().expect("random source");
    let b = BearerToken::generate().expect("random source");
    assert_ne!(a, b);
    assert_eq!(a.expose().len(), 64);
    assert!(
        a.expose()
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    assert_eq!(BearerToken::parse(a.expose()), Ok(a));
}

/// Stored tokens must be long and visible ASCII.
#[test]
fn stored_tokens_are_validated() {
    assert_eq!(
        BearerToken::parse(&"a".repeat(31)),
        Err(TokenError::Malformed)
    );
    assert_eq!(
        BearerToken::parse(&format!("{} b", "a".repeat(40))),
        Err(TokenError::Malformed)
    );
    assert_eq!(
        BearerToken::parse(&"é".repeat(40)),
        Err(TokenError::Malformed)
    );
    assert!(TokenError::Malformed.to_string().contains("32"));
    assert_ne!(TokenError::Random.to_string(), "");
}

/// Matching is exact: equal tokens match, a prefix, an extension or a
/// one-character change does not; Debug never shows the token.
#[test]
fn matching_is_exact_and_debug_is_redacted() {
    let t = token();
    assert!(t.matches(&"t".repeat(64)));
    assert!(!t.matches(&"t".repeat(65)));
    assert!(!t.matches(&"t".repeat(32)));
    assert!(!t.matches(&format!("{}u", "t".repeat(63))));
    assert!(!format!("{t:?}").contains("tttt"));
}
