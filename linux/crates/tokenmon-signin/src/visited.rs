//! The pages a sign-in window has visited, as cookie-lookup URLs.
//!
//! WebKitGTK 4.0 has no "all cookies" call before 2.42: its cookie manager
//! answers per URL. The 4.0 helper therefore remembers where the views went
//! and asks for the cookies of each of those places. The cookie jar applies
//! the domain and path rules, so asking for `https://claude.ai/` returns the
//! `.claude.ai` cookies as well.

/// The most places remembered; a sign-in visits a handful.
pub const MAX_PLACES: usize = 48;

/// The places visited, oldest first, without duplicates.
#[derive(Debug, Default)]
pub struct VisitedPlaces {
    urls: Vec<String>,
}

/// Splits `scheme://authority/path` at the end of the path: the query and the
/// fragment are dropped, and only http(s) is kept.
fn normalize(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    let rest = &rest[..end];
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    // Credentials in the authority are never part of a lookup.
    let host = authority
        .rsplit('@')
        .next()
        .unwrap_or(authority)
        .to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let scheme = scheme.to_ascii_lowercase();
    Some((
        format!("{scheme}://{host}/"),
        format!("{scheme}://{host}{path}"),
    ))
}

impl VisitedPlaces {
    /// Remembers `url` and its site root; anything that is not http(s) is
    /// ignored. Once [`MAX_PLACES`] are held, new places are dropped.
    pub fn record(&mut self, url: &str) {
        let Some((root, page)) = normalize(url) else {
            return;
        };
        for candidate in [root, page] {
            if self.urls.len() < MAX_PLACES && !self.urls.contains(&candidate) {
                self.urls.push(candidate);
            }
        }
    }

    /// The URLs to ask the cookie jar about.
    pub fn urls(&self) -> &[String] {
        &self.urls
    }
}
