//! Human-readable model names (spec 03 section 3.9).

fn brand(lower: &str) -> Option<&'static str> {
    Some(match lower {
        "gpt" => "GPT",
        "glm" => "GLM",
        "minimax" => "MiniMax",
        "deepseek" => "DeepSeek",
        "mimo" => "MiMo",
        "hy3" => "HY3",
        _ => return None,
    })
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit())
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(chars).collect::<String>()
    })
}

/// Human-readable model name, e.g. `gpt-5.4-mini` becomes `GPT-5.4 Mini`.
///
/// Never panics on arbitrary Unicode; an id with no words is returned as is.
///
/// # Examples
///
/// ```
/// use tokenmon_core::model_name::display_name;
/// assert_eq!(display_name("gpt-5.4-mini"), "GPT-5.4 Mini");
/// assert_eq!(display_name("opus-5-5"), "Opus 5.5");
/// ```
pub fn display_name(id: &str) -> String {
    if id.to_lowercase().contains("muse-spark") {
        return "Muse Spark".to_owned();
    }
    let mut words: Vec<String> = Vec::new();
    for part in id.split('-').filter(|p| !p.is_empty()) {
        let merged = words.last().and_then(|prev| {
            if is_digits(part) && prev.chars().all(|c| c.is_ascii_digit() || c == '.') {
                Some(format!("{prev}.{part}"))
            } else if (prev == "GPT" || prev == "GLM")
                && part.chars().next().is_some_and(|c| c.is_ascii_digit())
            {
                Some(format!("{prev}-{part}"))
            } else {
                None
            }
        });
        match merged {
            Some(m) => {
                words.pop();
                words.push(m);
            }
            None => words.push(
                brand(&part.to_lowercase()).map_or_else(|| capitalize_first(part), str::to_owned),
            ),
        }
    }
    if words.is_empty() {
        id.to_owned()
    } else {
        words.join(" ")
    }
}
