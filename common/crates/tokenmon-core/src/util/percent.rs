//! Strict percent-decoding.

/// Strict percent-decoding like Foundation's `removingPercentEncoding`:
/// `None` on a malformed escape or when the result is not UTF-8.
///
/// # Examples
///
/// ```
/// use tokenmon_core::util::percent_decode;
/// assert_eq!(percent_decode("a%20b").as_deref(), Some("a b"));
/// assert_eq!(percent_decode("%zz"), None);
/// assert_eq!(percent_decode("%+f"), None);
/// ```
pub fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            let hi = char::from(hex[0]).to_digit(16)?;
            let lo = char::from(hex[1]).to_digit(16)?;
            out.push(u8::try_from(hi * 16 + lo).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
