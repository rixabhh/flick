//! Privacy-bounded context shaping shared by Reply and Dictation.

use crate::active_target::ActiveTarget;
use std::collections::HashSet;

pub const MAX_CONTEXT_CHARS: usize = 12_000;
pub const MAX_HINTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextSource {
    Selection,
    Accessibility,
    WindowOcr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextSnapshot {
    pub target: ActiveTarget,
    pub source: ContextSource,
    pub text: String,
    pub hints: Vec<String>,
}

impl ContextSnapshot {
    pub fn new(target: ActiveTarget, source: ContextSource, text: &str) -> Self {
        let text = bounded_text(text);
        let hints = vocabulary_hints(&text);
        Self {
            target,
            source,
            text,
            hints,
        }
    }
}

pub fn bounded_text(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_CONTEXT_CHARS)
        .collect()
}

/// Derive transcription vocabulary without retaining a second copy of the app
/// snapshot. Names, acronyms, mixed-case product terms, and digit-bearing terms
/// are useful hints; common prose stays out of the hint list.
pub fn vocabulary_hints(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut hints = Vec::new();
    for raw in text.split_whitespace() {
        let token = raw.trim_matches(|ch: char| !ch.is_alphanumeric() && ch != '-' && ch != '_');
        if token.chars().count() < 2 || token.chars().count() > 48 {
            continue;
        }
        let has_upper = token.chars().any(char::is_uppercase);
        let has_lower = token.chars().any(char::is_lowercase);
        let has_digit = token.chars().any(|ch| ch.is_ascii_digit());
        let all_upper = has_upper && !has_lower;
        let title_case = token.chars().next().is_some_and(char::is_uppercase) && has_lower;
        let product_case = has_upper && has_lower && !title_case;
        if !(all_upper || title_case || product_case || has_digit) {
            continue;
        }
        let key = token.to_ascii_lowercase();
        if seen.insert(key) {
            hints.push(token.to_string());
            if hints.len() == MAX_HINTS {
                break;
            }
        }
    }
    hints
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_and_normalizes_context_text() {
        assert_eq!(bounded_text("  Hello\n\nFlick   team "), "Hello Flick team");
        let long = "x".repeat(MAX_CONTEXT_CHARS + 50);
        assert_eq!(bounded_text(&long).chars().count(), MAX_CONTEXT_CHARS);
    }

    #[test]
    fn extracts_transient_domain_vocabulary() {
        let hints =
            vocabulary_hints("Rishabh discussed PyxsOS, API V2 and normal words with RISHABH.");
        assert!(hints.contains(&"Rishabh".to_string()));
        assert!(hints.contains(&"PyxsOS".to_string()));
        assert!(hints.contains(&"API".to_string()));
        assert!(hints.contains(&"V2".to_string()));
        assert!(!hints.contains(&"normal".to_string()));
    }

    #[test]
    fn deduplicates_hints_case_insensitively() {
        let hints = vocabulary_hints("Flick FLICK flick");
        assert_eq!(hints.len(), 1);
    }
}
