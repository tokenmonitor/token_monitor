//! Model rows carry the company badge Swift draws (`ModelCompanyLogo`): the
//! mapping from a model name to a logo key, and which panels use it.
#![allow(missing_docs, clippy::unwrap_used)]

use tokenmon_ui::panels::common::company_logo_key;

/// Port of Swift `ModelCompany.forModelID`: every company with an asset maps to
/// its logo key, Muse Spark is Meta, and Muse alone or unknown names have none.
#[test]
fn test_company_logo_keys_follow_the_swift_mapping() {
    for (model, key) in [
        ("claude-opus-5-5", Some("anthropic")),
        ("Anthropic Sonnet", Some("anthropic")),
        ("gpt-5-codex", Some("openai")),
        ("OpenAI o4", Some("openai")),
        ("Kimi K2", Some("kimi")),
        ("qwen3-coder", Some("alibaba")),
        ("GLM 4.6", Some("zai")),
        ("MiMo V2", Some("minimax")),
        ("MiniMax M2", Some("minimax")),
        ("DeepSeek V3", Some("deepseek")),
        ("nvidia/nemotron", Some("nvidia")),
        ("muse-spark", Some("meta")),
        ("muse_spark-2", Some("meta")),
        ("Llama 4", Some("meta")),
        ("muse-other", None),
        ("grok-4", None),
        ("", None),
    ] {
        assert_eq!(company_logo_key(model), key, "{model}");
    }
}

/// Every key the mapping can return is one `Logos.image` knows (the SVG or PNG
/// exists under `ui/assets/logos`).
#[test]
fn test_every_logo_key_has_an_asset() {
    let logos = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/assets/logos");
    for key in [
        "anthropic",
        "openai",
        "kimi",
        "alibaba",
        "zai",
        "minimax",
        "deepseek",
        "nvidia",
        "meta",
    ] {
        let has = ["svg", "png"]
            .iter()
            .any(|e| logos.join(format!("{key}.{e}")).exists());
        assert!(has, "{key}");
    }
}
