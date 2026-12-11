//! Platform-neutral shortcut parsing and conflict validation.

use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutAction {
    Reply,
    Dictation,
    CopyLastResult,
    PastePlainText,
}

impl ShortcutAction {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Reply => "Reply",
            Self::Dictation => "Dictation",
            Self::CopyLastResult => "Copy last result",
            Self::PastePlainText => "Paste as plain text",
        }
    }
}

pub fn normalize(value: &str) -> Result<String, String> {
    let mut modifiers = [false; 4];
    let mut key = None;

    for token in value
        .split('+')
        .map(|part| part.trim().to_ascii_uppercase())
    {
        if token.is_empty() {
            return Err("Do not leave an empty shortcut part.".into());
        }
        let modifier = match token.as_str() {
            "CTRL" | "CONTROL" => Some(0),
            "ALT" | "OPTION" => Some(1),
            "SHIFT" => Some(2),
            "CMD" | "COMMAND" | "META" => Some(3),
            _ => None,
        };
        if let Some(index) = modifier {
            if modifiers[index] {
                return Err("Do not repeat a modifier.".into());
            }
            modifiers[index] = true;
            continue;
        }

        let normalized = match token.as_str() {
            "SPACE" => "Space".to_string(),
            token if token.len() == 1 && token.bytes().all(|b| b.is_ascii_alphanumeric()) => {
                token.to_string()
            }
            token
                if token
                    .strip_prefix('F')
                    .and_then(|n| n.parse::<u8>().ok())
                    .is_some_and(|n| (1..=12).contains(&n)) =>
            {
                token.to_string()
            }
            _ => return Err("Use a letter, number, Space, or F1-F12.".into()),
        };
        if key.replace(normalized).is_some() {
            return Err("Use one key with your modifiers.".into());
        }
    }

    if !modifiers[0] && !modifiers[1] && !modifiers[3] {
        return Err("Include Control, Alt/Option, or Command.".into());
    }
    let key = key.ok_or("Choose a key as well as modifiers.")?;
    let mut parts = Vec::new();
    for (index, name) in ["Ctrl", "Alt", "Shift", "Cmd"].iter().enumerate() {
        if modifiers[index] {
            parts.push((*name).to_string());
        }
    }
    parts.push(key);
    let shortcut = parts.join("+");

    if matches!(
        shortcut.as_str(),
        "Alt+F4" | "Cmd+Q" | "Cmd+L" | "Ctrl+C" | "Ctrl+V" | "Cmd+C" | "Cmd+V"
    ) {
        return Err("That shortcut is reserved. Choose another.".into());
    }
    Ok(shortcut)
}

pub fn validate_bindings(bindings: &[(ShortcutAction, &str)]) -> Result<Vec<String>, String> {
    let mut used = HashSet::new();
    let mut normalized = Vec::with_capacity(bindings.len());
    for (action, value) in bindings {
        let value = normalize(value).map_err(|error| format!("{}: {error}", action.label()))?;
        if !used.insert(value.clone()) {
            return Err(format!(
                "{} conflicts with another Flick action.",
                action.label()
            ));
        }
        normalized.push(value);
    }
    Ok(normalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_supported_chords() {
        assert_eq!(normalize("option + control + r").unwrap(), "Ctrl+Alt+R");
        assert_eq!(normalize("Cmd+Shift+2").unwrap(), "Shift+Cmd+2");
        assert_eq!(normalize("ctrl + space").unwrap(), "Ctrl+Space");
    }

    #[test]
    fn rejects_ambiguous_or_reserved_chords() {
        for bad in [
            "",
            "R",
            "Shift+A",
            "Ctrl++R",
            "Ctrl+R+T",
            "Alt+F4",
            "Ctrl+Ctrl+R",
            "Ctrl+C",
            "Ctrl+V",
        ] {
            assert!(normalize(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn rejects_duplicate_actions() {
        let bindings = [
            (ShortcutAction::Reply, "Ctrl+Shift+Space"),
            (ShortcutAction::Dictation, "Ctrl+Shift+Space"),
        ];
        assert!(validate_bindings(&bindings).is_err());
    }
}
