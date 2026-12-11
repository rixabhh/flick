//! Native credential storage for provider keys.
//!
//! Multiple rotating keys are encoded as a JSON list inside one OS credential.
//! No secret value is logged or written to Flick's configuration files.

const SERVICE: &str = "com.rixabhh.flick";

fn account(provider: &str) -> String {
    let provider = provider
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || *character == '-' || *character == '_'
        })
        .collect::<String>();
    format!(
        "{}_api_keys",
        if provider.is_empty() {
            "gemini"
        } else {
            &provider
        }
    )
}

fn entry(provider: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, &account(provider))
        .map_err(|error| format!("Could not access the OS credential store: {error}"))
}

pub fn load_provider_keys(provider: &str) -> Result<Vec<String>, String> {
    let value = match entry(provider)?.get_password() {
        Ok(value) => value,
        Err(keyring::Error::NoEntry) => return Ok(Vec::new()),
        Err(error) => return Err(format!("Could not read provider keys: {error}")),
    };
    if let Ok(keys) = serde_json::from_str::<Vec<String>>(&value) {
        return Ok(normalize(keys));
    }
    Ok(normalize(vec![value]))
}

pub fn save_provider_keys(provider: &str, keys: &[String]) -> Result<(), String> {
    let keys = normalize(keys.to_vec());
    if keys.is_empty() {
        return delete_provider_keys(provider);
    }
    let value = serde_json::to_string(&keys)
        .map_err(|error| format!("Could not encode provider keys: {error}"))?;
    entry(provider)?
        .set_password(&value)
        .map_err(|error| format!("Could not save provider keys: {error}"))
}

pub fn delete_provider_keys(provider: &str) -> Result<(), String> {
    match entry(provider)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("Could not remove provider keys: {error}")),
    }
}

fn normalize(keys: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for key in keys {
        let key = key.trim().to_string();
        if !key.is_empty() && !out.contains(&key) {
            out.push(key);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn key_lists_are_trimmed_and_deduplicated_without_logging_values() {
        assert_eq!(
            normalize(vec![" first ".into(), "second".into(), "first".into()]),
            vec!["first", "second"]
        );
    }
}
