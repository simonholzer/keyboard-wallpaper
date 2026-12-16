//! Autocomplete for installed apps and manual keywords.
//!
//! Matching ignores case, spaces and punctuation, so `visual st` finds
//! "Visual Studio Code". Every word boundary of an app name can be a starting
//! point, so `chrome` also finds "Google Chrome". A suggestion stays while
//! the user keeps typing; the session only ends after a real idle pause.

use crate::config::Keyword;
use std::collections::HashSet;

/// How long a typing session stays alive without a key press.
pub const IDLE_SECONDS: f32 = 5.0;

/// Lower-case letters and digits only; spaces and punctuation are dropped.
pub fn normalize(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect()
}

/// Alphanumeric words of `s`, lower-cased and stripped of punctuation.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .map(normalize)
        .filter(|w| !w.is_empty())
        .collect()
}

/// All prefixes that can complete this candidate: the full name, the name
/// starting at each later word boundary, and a manual keyword's typed word.
fn candidate_keys(k: &Keyword) -> Vec<(String, usize)> {
    let mut keys = Vec::new();
    let parts = words(&k.label);
    for i in 0..parts.len() {
        keys.push((parts[i..].concat(), i));
    }
    let keyword = normalize(&k.word.iter().collect::<String>());
    if !keyword.is_empty() {
        keys.push((keyword, 0));
    }
    keys
}

/// Best match rank for a candidate: 0 = full name equal, 1 = full name starts
/// with the text, 2 = a later word equals it, 3 = a later word starts with it.
/// Lower is better; `None` means no match.
fn rank(typed: &[String], keys: &[(String, usize)]) -> Option<u8> {
    let mut best: Option<u8> = None;
    for start in 0..typed.len() {
        let phrase: String = typed[start..].concat();
        if phrase.is_empty() { continue; }
        for (key, at) in keys {
            if !key.starts_with(&phrase) { continue; }
            let r = match (*at == 0, key == &phrase) {
                (true, true) => 0,
                (true, false) => 1,
                (false, true) => 2,
                (false, false) => 3,
            };
            best = Some(best.map_or(r, |b| b.min(r)));
        }
    }
    best
}

/// The single best matching app or keyword for the typed text.
pub fn top_suggestion(typed: &str, keywords: &[Keyword], apps: &[Keyword]) -> Option<Keyword> {
    let typed_words = words(typed);
    if typed_words.is_empty() { return None; }

    let mut seen = HashSet::new();
    let mut best: Option<(u8, usize, String, Keyword)> = None;
    for k in keywords.iter().chain(apps) {
        if k.open.trim().is_empty() || k.label.trim().is_empty() { continue; }
        let id = k.label.trim().to_lowercase();
        if !seen.insert(id) { continue; }
        let Some(r) = rank(&typed_words, &candidate_keys(k)) else { continue; };
        let len = k.label.chars().count();
        let lower = k.label.to_lowercase();
        let better = best.as_ref().is_none_or(|(br, bl, bs, _)| {
            (r, len) < (*br, *bl) || ((r, len) == (*br, *bl) && lower.as_str() < bs.as_str())
        });
        if better { best = Some((r, len, lower, k.clone())); }
    }
    best.map(|b| b.3)
}

#[cfg(test)]
#[allow(clippy::needless_update)] // the Linux Keyword has no extra fields
mod tests {
    use super::*;

    fn app(label: &str) -> Keyword {
        let word = normalize(label);
        Keyword { word: word.chars().collect(), label: label.into(), open: format!("open:{label}"), ..Default::default() }
    }

    fn key(word: &str, label: &str) -> Keyword {
        Keyword { word: word.chars().collect(), label: label.into(), open: format!("open:{label}"), ..Default::default() }
    }

    fn top(text: &str, keywords: &[Keyword], apps: &[Keyword]) -> Option<String> {
        top_suggestion(text, keywords, apps).map(|k| k.label)
    }

    #[test]
    fn normalizes_case_spaces_and_punctuation() {
        assert_eq!(normalize("Visual Studio Code!"), "visualstudiocode");
        assert_eq!(normalize("  Google-Chrome  "), "googlechrome");
    }

    #[test]
    fn completes_long_names_with_spaces() {
        let apps = [app("Visual Studio Code")];
        assert_eq!(top("vis", &[], &apps).as_deref(), Some("Visual Studio Code"));
        assert_eq!(top("visual st", &[], &apps).as_deref(), Some("Visual Studio Code"));
        assert_eq!(top("Visual Studio C", &[], &apps).as_deref(), Some("Visual Studio Code"));
    }

    #[test]
    fn completes_the_full_name() {
        let apps = [app("Visual Studio Code")];
        assert_eq!(top("visual studio code", &[], &apps).as_deref(), Some("Visual Studio Code"));
        assert_eq!(top("visualx", &[], &apps), None);
        assert_eq!(top("", &[], &apps), None);
    }

    #[test]
    fn matches_later_words_and_manual_keywords() {
        let apps = [app("Google Chrome"), app("Microsoft Edge")];
        assert_eq!(top("chr", &[], &apps).as_deref(), Some("Google Chrome"));
        assert_eq!(top("edg", &[], &apps).as_deref(), Some("Microsoft Edge"));
        let keys = [key("notes", "Obsidian")];
        assert_eq!(top("not", &keys, &[]).as_deref(), Some("Obsidian"));
    }

    #[test]
    fn ignores_text_before_the_app_name() {
        let apps = [app("Google Chrome"), app("Visual Studio Code")];
        assert_eq!(top("open goo", &[], &apps).as_deref(), Some("Google Chrome"));
        assert_eq!(top("open visual st", &[], &apps).as_deref(), Some("Visual Studio Code"));
    }

    #[test]
    fn prefers_manual_keyword_over_discovered_app() {
        let keys = [key("chrome", "Chrome")];
        let apps = [app("Google Chrome")];
        assert_eq!(top("chr", &keys, &apps).as_deref(), Some("Chrome"));
    }
}
