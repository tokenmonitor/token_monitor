//! The 4.0 helper's cookie lookups: which places to ask about, and merging the
//! answers.

use tokenmon_signin::collector::CookieCollector;
use tokenmon_signin::visited::{MAX_PLACES, VisitedPlaces};
use tokenmon_signin_protocol::CookieItem;

fn cookie(name: &str, domain: &str, path: &str, value: &str) -> CookieItem {
    CookieItem {
        name: name.to_owned(),
        value: value.to_owned(),
        domain: domain.to_owned(),
        path: path.to_owned(),
        secure: true,
        http_only: true,
        expires_unix: None,
    }
}

/// A visited page gives its site root and its path, without query, fragment
/// or credentials, and a repeat adds nothing.
#[test]
fn records_root_and_path_once() {
    let mut v = VisitedPlaces::default();
    v.record("https://user:pw@Claude.ai/login/step?next=%2F#frag");
    v.record("https://claude.ai/login/step");
    assert_eq!(
        v.urls(),
        ["https://claude.ai/", "https://claude.ai/login/step"]
    );
}

/// Only http and https places are cookie scopes; a bare host gets a `/`.
#[test]
fn ignores_other_schemes_and_defaults_the_path() {
    let mut v = VisitedPlaces::default();
    v.record("about:blank");
    v.record("file:///etc/passwd");
    v.record("https://");
    v.record("http://localhost:8080");
    assert_eq!(v.urls(), ["http://localhost:8080/"]);
}

/// The list is bounded so a page cannot grow the helper without limit.
#[test]
fn is_bounded() {
    let mut v = VisitedPlaces::default();
    for i in 0..(MAX_PLACES * 2) {
        v.record(&format!("https://h{i}.example/"));
    }
    assert_eq!(v.urls().len(), MAX_PLACES);
}

/// The merged list is released only after the last lookup answers, and the
/// same cookie from two lookups appears once.
#[test]
fn collector_waits_for_every_answer_and_dedupes() {
    let mut c = CookieCollector::new(3);
    assert!(c.add(vec![cookie("sid", ".claude.ai", "/", "a")]).is_none());
    assert!(
        c.add(vec![
            cookie("sid", ".claude.ai", "/", "a"),
            cookie("sid", ".claude.ai", "/api", "b")
        ])
        .is_none()
    );
    let all = c.add(Vec::new()).expect("last answer");
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].path, "/api");
}

/// A failed lookup (an empty answer) still counts, so the parent is never
/// left waiting.
#[test]
fn collector_with_no_lookups_finishes_empty_on_first_answer() {
    let mut c = CookieCollector::new(1);
    assert_eq!(c.add(Vec::new()), Some(Vec::new()));
}
