//! The provider logomarks the status item draws: the same SVG marks the Slint
//! panels use, which are the marks of the Swift app's asset catalog (Anthropic
//! "A\", OpenAI, Grok, Cursor, ...). AppKit rasterizes and tints them as
//! templates, exactly like the Swift `drawProviderIcon`.

use tokenmon_core::ProviderId;

macro_rules! logo {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../common/crates/tokenmon-ui/ui/assets/logos/",
            $name
        ))
    };
}

/// SVG source of `provider`'s logomark (`Overview` is the TokenMon mark).
///
/// ```
/// use tokenmon_core::ProviderId;
/// let svg = tokenmon_macos::logos::logo_svg(ProviderId::Claude);
/// assert!(svg.starts_with(b"<svg"));
/// ```
pub fn logo_svg(provider: ProviderId) -> &'static [u8] {
    match provider {
        ProviderId::Overview => logo!("tokenmon-mark.svg"),
        ProviderId::Grok => logo!("grok.svg"),
        ProviderId::Grokbot => logo!("grokbot.svg"),
        ProviderId::Cursor => logo!("cursor.svg"),
        ProviderId::Claude => logo!("anthropic.svg"),
        ProviderId::ChatGpt => logo!("openai.svg"),
        ProviderId::OpenCode => logo!("opencode.svg"),
        ProviderId::OpenRouter => logo!("openrouter.svg"),
        ProviderId::Gemini => logo!("gemini.svg"),
    }
}
