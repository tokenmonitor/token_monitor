//! Merges the cookie answers of several per-URL lookups into one list.

use tokenmon_signin_protocol::CookieItem;

/// Waits for `expected` answers, then yields every cookie once.
#[derive(Debug)]
pub struct CookieCollector {
    pending: usize,
    items: Vec<CookieItem>,
}

impl CookieCollector {
    /// A collector for `expected` lookups.
    pub fn new(expected: usize) -> Self {
        Self {
            pending: expected,
            items: Vec::new(),
        }
    }

    /// Adds one lookup's cookies (an empty list for a failed lookup). Returns
    /// the merged result when this was the last answer, `None` before that.
    /// Cookies with the same name, domain and path are kept once.
    pub fn add(&mut self, cookies: Vec<CookieItem>) -> Option<Vec<CookieItem>> {
        for c in cookies {
            let known = self
                .items
                .iter()
                .any(|k| k.name == c.name && k.domain == c.domain && k.path == c.path);
            if !known {
                self.items.push(c);
            }
        }
        self.pending = self.pending.saturating_sub(1);
        (self.pending == 0).then(|| std::mem::take(&mut self.items))
    }
}
