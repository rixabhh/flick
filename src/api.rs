//! Provider calls: Gemini, Groq, and user-defined OpenAI-compatible endpoints.
//!
//! One attempt per configured key; rate-limited and rejected keys are benched
//! exactly like the original app, so a bad key cannot wedge every request.

use crate::config::{Config, SYSTEM_PROMPT_PREFIX};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const MAX_RESPONSE_BYTES: usize = 1_048_576;
const INVALID_KEY_TTL: Duration = Duration::from_secs(900);

pub fn gemini_model_params(model: &str) -> Option<&'static str> {
    match model {
        "gemini-3.5-flash-lite" => Some("low"),
        "gemini-3.6-flash" => Some("minimal"),
        _ => None,
    }
}

pub fn groq_model_params(model: &str) -> Map<String, Value> {
    let mut map = Map::new();
    match model {
        "openai/gpt-oss-120b" => {
            map.insert("reasoning_effort".into(), json!("medium"));
            map.insert("include_reasoning".into(), json!(false));
        }
        "qwen/qwen3.6-27b" => {
            map.insert("reasoning_effort".into(), json!("none"));
        }
        _ => {}
    }
    map
}

pub fn is_retired(provider: &str, model: &str) -> bool {
    match provider {
        "gemini" => matches!(model, "gemini-2.5-flash-lite" | "gemini-flash-latest"),
        "groq" => matches!(
            model,
            "llama-3.3-70b-versatile"
                | "llama-4-scout"
                | "meta-llama/llama-4-scout-17b-16e-instruct"
        ),
        _ => false,
    }
}

#[derive(Default)]
pub struct KeyManager {
    robin: usize,
    rate_limited: HashMap<String, Instant>,
    invalid: HashMap<String, Instant>,
}

impl KeyManager {
    pub fn next_key(&mut self, keys: &[String], tried: &HashSet<String>) -> Option<String> {
        let now = Instant::now();
        self.invalid.retain(|_, until| *until > now);
        self.rate_limited.retain(|_, until| *until > now);
        let valid: Vec<&String> = keys
            .iter()
            .filter(|key| {
                !tried.contains(*key)
                    && !self.invalid.contains_key(*key)
                    && !self.rate_limited.contains_key(*key)
            })
            .collect();
        if valid.is_empty() {
            return None;
        }
        let key = valid[self.robin % valid.len()].clone();
        self.robin = self.robin.wrapping_add(1);
        Some(key)
    }

    pub fn report_rate_limit(&mut self, key: &str, seconds: u64) {
        let cooldown = seconds.clamp(1, 600);
        self.rate_limited.insert(
            key.to_string(),
            Instant::now() + Duration::from_secs(cooldown),
        );
    }

    pub fn mark_invalid(&mut self, key: &str) {
        self.invalid
            .insert(key.to_string(), Instant::now() + INVALID_KEY_TTL);
    }

    pub fn clear_invalid(&mut self) {
        self.invalid.clear();
    }

    pub fn clear_rate_limits(&mut self) {
        self.rate_limited.clear();
    }

    pub fn is_invalid(&self, key: &str) -> bool {
        self.invalid
            .get(key)
            .is_some_and(|until| *until > Instant::now())
    }

    pub fn invalid_count(&self, keys: &[String]) -> usize {
        keys.iter().filter(|k| self.is_invalid(k)).count()
    }

    pub fn rate_limited_count(&self, keys: &[String]) -> usize {
        let now = Instant::now();
        keys.iter()
            .filter(|k| self.rate_limited.get(*k).is_some_and(|until| *until > now))
            .count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FailureKind {
    Response,
    TooLarge,
    RateLimit,
    InvalidKey,
    Server,
    Network,
    Other,
}

#[derive(Debug)]
struct Failure {
    kind: FailureKind,
    message: String,
    retry_after: Option<u64>,
}

impl Failure {
    fn new(kind: FailureKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retry_after: None,
        }
    }

    fn response(message: impl Into<String>) -> Self {
        Self::new(FailureKind::Response, message)
    }
}

fn client() -> &'static reqwest::blocking::Client {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(45))
            .user_agent("Flick/1.0")
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new())
    })
}

fn read_bounded(resp: reqwest::blocking::Response) -> Result<Vec<u8>, Failure> {
    let mut buf = Vec::new();
    resp.take((MAX_RESPONSE_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| Failure::new(FailureKind::Network, format!("Network error: {e}")))?;
    if buf.len() > MAX_RESPONSE_BYTES {
        return Err(Failure::response(
            "Provider response was too large. Try again.",
        ));
    }
    Ok(buf)
}

fn parse_api_error(body: &str) -> (String, String) {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return (String::new(), String::new());
    };
    let Some(err) = v.get("error") else {
        return (String::new(), String::new());
    };
    if let Some(s) = err.as_str() {
        return (String::new(), s.to_string());
    }
    (
        err.get("code").map(value_to_string).unwrap_or_default(),
        err.get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    )
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn strip_markdown_fences(text: &str) -> String {
    let result = text.trim();
    if !result.starts_with("```") {
        return result.to_string();
    }
    let mut lines: Vec<&str> = result.lines().collect();
    if lines.first().is_some_and(|l| l.starts_with("```")) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    if lines.last().is_some_and(|l| l.starts_with("```")) {
        lines.pop();
    }
    let stripped = lines.join("\n").trim().to_string();
    if stripped.is_empty() {
        result.to_string()
    } else {
        stripped
    }
}

pub fn is_model_refusal(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let head: String = text
        .trim()
        .chars()
        .take(200)
        .collect::<String>()
        .to_lowercase()
        .replace(['\u{2019}', '\u{2018}'], "'");
    const SIGNATURES: [&str; 30] = [
        "i can't help with that",
        "i cannot help with that",
        "i can't help you with that",
        "i cannot help you with that",
        "i can't assist with that",
        "i cannot assist with that",
        "i can't comply",
        "i cannot comply",
        "i can't generate that",
        "i cannot generate that",
        "i won't be able to help with that",
        "i'm unable to help with that",
        "i am unable to help with that",
        "i'm not able to help with that",
        "i am not able to help with that",
        "can't fulfill the request",
        "cannot fulfill the request",
        "can't fulfill this request",
        "cannot fulfill this request",
        "can't fulfill your request",
        "cannot fulfill your request",
        "unable to fulfill the request",
        "unable to fulfill this request",
        "unable to fulfill your request",
        "as an ai,",
        "as an ai language model",
        "as an ai assistant",
        "violates safety guidelines",
        "violates our safety",
        "against our safety guidelines",
    ];
    SIGNATURES.iter().any(|sig| head.contains(sig))
}

fn wrap_user_text(text: &str) -> String {
    format!("<input>\n{text}\n</input>")
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn classify_status(status: u16) -> FailureKind {
    match status {
        413 => FailureKind::TooLarge,
        429 => FailureKind::RateLimit,
        401 | 403 => FailureKind::InvalidKey,
        500..=599 => FailureKind::Server,
        _ => FailureKind::Other,
    }
}

fn call_gemini(cfg: &Config, key: &str, text: &str, system: &str) -> Result<String, Failure> {
    let url = format!(
        "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
        urlencode(&cfg.model)
    );
    let mut gen_config = json!({ "temperature": cfg.temperature });
    if let Some(level) = gemini_model_params(&cfg.model) {
        gen_config["thinkingConfig"] = json!({ "thinkingLevel": level });
    }
    let safety: Vec<Value> = [
        "HARM_CATEGORY_HARASSMENT",
        "HARM_CATEGORY_HATE_SPEECH",
        "HARM_CATEGORY_SEXUALLY_EXPLICIT",
        "HARM_CATEGORY_DANGEROUS_CONTENT",
        "HARM_CATEGORY_CIVIC_INTEGRITY",
    ]
    .iter()
    .map(|cat| json!({ "category": cat, "threshold": "BLOCK_NONE" }))
    .collect();
    let body = json!({
        "systemInstruction": { "parts": [{ "text": system }] },
        "contents": [{ "parts": [{ "text": wrap_user_text(text) }] }],
        "safetySettings": safety,
        "generationConfig": gen_config,
    });

    let resp = client()
        .post(&url)
        .header("Content-Type", "application/json")
        .header("x-goog-api-key", key)
        .json(&body)
        .send()
        .map_err(|e| Failure::new(FailureKind::Network, format!("Network error: {e}")))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let bytes = read_bounded(resp).unwrap_or_default();
        let body_text = String::from_utf8_lossy(&bytes);
        return Err(http_failure(status, &body_text, retry_after, &cfg.model));
    }
    let bytes = read_bounded(resp)?;
    let data: Value = serde_json::from_slice(&bytes)
        .map_err(|_| Failure::response("Provider returned an unreadable response. Try again."))?;
    let candidates = data
        .get("candidates")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if candidates.is_empty() {
        let block = data
            .get("promptFeedback")
            .and_then(|v| v.get("blockReason"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !block.is_empty() {
            return Err(Failure::response(format!(
                "Prompt blocked by safety filters ({block}). Try rephrasing."
            )));
        }
        return Err(Failure::response(
            "Provider returned an unexpected response. Try again.",
        ));
    }
    let first = &candidates[0];
    let finish = first
        .get("finishReason")
        .and_then(Value::as_str)
        .unwrap_or("");
    if matches!(
        finish,
        "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" | "SPII" | "BLOCKLIST"
    ) {
        return Err(Failure::response(
            "Response blocked by safety filters. Try rephrasing.",
        ));
    }
    let parts = first
        .get("content")
        .and_then(|c| c.get("parts"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if parts.is_empty() {
        return Err(Failure::response("Model returned no content. Try again."));
    }
    let result = parts[0]
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if result.is_empty() {
        return Err(Failure::response(
            "Model returned an empty response. Try again.",
        ));
    }
    let cleaned = strip_markdown_fences(&result);
    if is_model_refusal(&cleaned) {
        return Err(Failure::response(
            "Response blocked by safety filters. Try rephrasing.",
        ));
    }
    Ok(cleaned)
}

fn call_openai_compatible(
    cfg: &Config,
    key: &str,
    text: &str,
    system: &str,
    endpoint: &str,
) -> Result<String, Failure> {
    let url = format!("{}/chat/completions", endpoint.trim_end_matches('/'));
    let mut body = json!({
        "model": cfg.model,
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": wrap_user_text(text) }
        ],
        "temperature": cfg.temperature,
    });
    if cfg.provider == "groq" {
        if let Some(obj) = body.as_object_mut() {
            for (k, v) in groq_model_params(&cfg.model) {
                obj.insert(k, v);
            }
        }
    }

    let resp = client()
        .post(&url)
        .header("Authorization", format!("Bearer {key}"))
        .header("Content-Type", "application/json")
        .json(&body)
        .send()
        .map_err(|e| Failure::new(FailureKind::Network, format!("Network error: {e}")))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok());
        let bytes = read_bounded(resp).unwrap_or_default();
        let body_text = String::from_utf8_lossy(&bytes);
        return Err(http_failure(status, &body_text, retry_after, &cfg.model));
    }
    let bytes = read_bounded(resp)?;
    let data: Value = serde_json::from_slice(&bytes)
        .map_err(|_| Failure::response("Provider returned an unreadable response. Try again."))?;
    let choice = data
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .ok_or_else(|| Failure::response("Provider returned an unreadable response. Try again."))?;
    if choice.get("finish_reason").and_then(Value::as_str) == Some("content_filter") {
        return Err(Failure::response(
            "Response blocked by the provider's content filter. Try rephrasing.",
        ));
    }
    let content = choice
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let result = content.trim();
    if result.is_empty() {
        return Err(Failure::response(
            "Model returned an empty response. Try again.",
        ));
    }
    let cleaned = strip_markdown_fences(result);
    if is_model_refusal(&cleaned) {
        return Err(Failure::response(
            "Response blocked by safety filters. Try rephrasing.",
        ));
    }
    Ok(cleaned)
}

fn http_failure(status: u16, body: &str, retry_after: Option<u64>, model: &str) -> Failure {
    let (code, message) = parse_api_error(body);
    let detail = if !message.is_empty() {
        message
    } else {
        body.chars().take(200).collect()
    };
    let kind = classify_status(status);
    let mut failure = match kind {
        FailureKind::TooLarge => Failure::new(
            FailureKind::TooLarge,
            "Text is too long for this model's per-minute token limit. Select less text and try again.",
        ),
        FailureKind::RateLimit => Failure::new(
            FailureKind::RateLimit,
            "All API keys are rate limited. Wait a moment and try again.",
        ),
        FailureKind::InvalidKey => Failure::new(
            FailureKind::InvalidKey,
            "API key rejected by the provider. Check your key in Services.",
        ),
        FailureKind::Server => Failure::new(
            FailureKind::Server,
            "Server error. Could not reach the API.",
        ),
        _ => Failure::new(
            FailureKind::Other,
            "Request failed. Check your settings in Services.",
        ),
    };
    failure.retry_after = retry_after;
    if status == 400 || status == 422 {
        let lower = detail.to_lowercase();
        let code_lower = code.to_lowercase();
        if code_lower.contains("api_key_invalid")
            || lower.contains("api_key_invalid")
            || lower.contains("api key not valid")
            || lower.contains("invalid api key")
        {
            failure.kind = FailureKind::InvalidKey;
            failure.message = "Invalid API key. Check your key in Services.".to_string();
            return failure;
        }
        if code_lower == "json_validate_failed"
            || lower.contains("failed to validate json")
            || lower.contains("failed_generation")
            || lower.contains("response_format")
        {
            failure.kind = FailureKind::Response;
            failure.message = "Response blocked by safety filters. Try rephrasing.".to_string();
            return failure;
        }
        failure.kind = FailureKind::Other;
        failure.message = if detail.is_empty() {
            "Request failed. Check your settings in Services.".to_string()
        } else {
            format!(
                "Request failed: {}",
                detail.chars().take(160).collect::<String>()
            )
        };
    }
    if status == 404 || code == "model_not_found" {
        failure.kind = FailureKind::Other;
        failure.message = format!(
            "Model '{model}' not found or not available to this key. Check the model in Services."
        );
    }
    failure
}

fn network_available() -> bool {
    use std::net::{TcpStream, ToSocketAddrs};
    for host in ["1.1.1.1:443", "8.8.8.8:443"] {
        if let Ok(mut addrs) = host.to_socket_addrs() {
            if let Some(addr) = addrs.next() {
                if TcpStream::connect_timeout(&addr, Duration::from_millis(1500)).is_ok() {
                    return true;
                }
            }
        }
    }
    false
}

/// Returns `(result, error_reason)`; exactly one side is set.
pub fn call_api(
    cfg: &Config,
    keys: &mut KeyManager,
    text: &str,
    prompt: &str,
) -> (Option<String>, Option<String>) {
    let system = format!("{SYSTEM_PROMPT_PREFIX}{prompt}");
    let max_attempts = cfg.api_keys.len().max(1);
    let mut tried: HashSet<String> = HashSet::new();
    let mut failure_reason: Option<String> = None;
    let mut last_error: Option<String> = None;

    for _ in 0..max_attempts {
        let Some(key) = keys.next_key(&cfg.api_keys, &tried) else {
            if cfg.api_keys.is_empty() {
                failure_reason = Some("No API keys configured. Add one in Services.".to_string());
            } else if keys.invalid_count(&cfg.api_keys) >= cfg.api_keys.len() {
                failure_reason = Some(if tried.len() > 1 {
                    format!(
                        "All {} API keys were rejected by the provider. Check your keys in Services.",
                        tried.len()
                    )
                } else if let Some(last) = tried.iter().next() {
                    let hint = if last.len() >= 4 {
                        format!(
                            "\u{2022}\u{2022}\u{2022}\u{2022}{}",
                            &last[last.len() - 4..]
                        )
                    } else {
                        "key".to_string()
                    };
                    format!(
                        "API key was rejected by the provider ({hint}). Check your key in Services."
                    )
                } else {
                    format!(
                        "All API keys were rejected by the provider. Check your keys, and that '{}' is available to them.",
                        cfg.model
                    )
                });
            } else if keys.rate_limited_count(&cfg.api_keys) >= cfg.api_keys.len() {
                failure_reason =
                    Some("All API keys are rate limited. Wait a moment and try again.".to_string());
            } else {
                failure_reason = Some("No API key was available for this request.".to_string());
            }
            break;
        };
        tried.insert(key.clone());

        let result = if cfg.provider == "gemini" {
            call_gemini(cfg, &key, text, &system)
        } else {
            let endpoint = crate::providers::by_id(&cfg.provider)
                .map(|p| p.base_url)
                .unwrap_or("");
            let endpoint = if crate::providers::needs_endpoint(&cfg.provider) {
                cfg.endpoint.trim().trim_end_matches('/')
            } else {
                endpoint
            };
            if endpoint.is_empty() {
                return (None, Some("Add an endpoint URL in Services.".to_string()));
            }
            call_openai_compatible(cfg, &key, text, &system, endpoint)
        };

        match result {
            Ok(value) => {
                return (Some(value), None);
            }
            Err(failure) => {
                last_error = Some(failure.message.clone());
                match failure.kind {
                    FailureKind::Response | FailureKind::TooLarge => {
                        return (None, Some(failure.message));
                    }
                    FailureKind::RateLimit => {
                        keys.report_rate_limit(&key, failure.retry_after.unwrap_or(60));
                        failure_reason = Some(failure.message);
                    }
                    FailureKind::InvalidKey => {
                        keys.mark_invalid(&key);
                        failure_reason = Some(failure.message);
                    }
                    FailureKind::Server => {
                        failure_reason = Some(failure.message);
                    }
                    FailureKind::Network => {
                        if !network_available() {
                            return (None, Some("No internet connection.".to_string()));
                        }
                        std::thread::sleep(Duration::from_secs(1));
                        failure_reason = Some(failure.message);
                    }
                    FailureKind::Other => {
                        return (None, Some(failure.message));
                    }
                }
            }
        }
    }

    let reason = failure_reason
        .or(last_error)
        .unwrap_or_else(|| "No API keys available.".to_string());
    (None, Some(reason))
}

/// Ask the provider with a tiny prompt using the given key. Returns the reply.
pub fn test_connection(cfg: &Config, key: &str) -> Result<String, String> {
    if key.trim().is_empty() {
        return Err("Add an API key first.".to_string());
    }
    let mut test_cfg = cfg.clone();
    test_cfg.api_keys = vec![key.trim().to_string()];
    if test_cfg.model.trim().is_empty() {
        test_cfg.model = crate::providers::default_model_for(&test_cfg.provider).to_string();
    }
    if test_cfg.model.trim().is_empty() {
        return Err("Choose a model before testing the connection.".to_string());
    }
    let mut keys = KeyManager::default();
    let (result, error) = call_api(&test_cfg, &mut keys, "ping", "Reply with exactly: OK");
    match result {
        Some(reply) => Ok(format!(
            "{} accepted the key and replied (\"{}\").",
            crate::providers::by_id(&test_cfg.provider)
                .map(|p| p.label)
                .unwrap_or(&test_cfg.provider),
            reply.chars().take(40).collect::<String>()
        )),
        None => Err(error.unwrap_or_else(|| "The provider did not answer.".to_string())),
    }
}

/// Fetch the provider's live catalog using one key.
pub fn fetch_models(cfg: &Config, key: &str) -> Result<Vec<String>, String> {
    if key.trim().is_empty() {
        return Err("Add an API key first.".to_string());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Flick/1.0")
        .build()
        .map_err(|e| e.to_string())?;

    let provider = crate::providers::by_id(&cfg.provider)
        .ok_or_else(|| format!("Unknown service '{}'.", cfg.provider))?;
    match provider.style {
        crate::providers::ApiStyle::Gemini => fetch_gemini_models(&client, key),
        crate::providers::ApiStyle::OpenAi => {
            let url = if crate::providers::needs_endpoint(provider.id) {
                if cfg.endpoint.trim().is_empty() {
                    return Err("Set an endpoint URL first.".to_string());
                }
                format!("{}/models", cfg.endpoint.trim().trim_end_matches('/'))
            } else if provider.models_url.is_empty() {
                return Err(format!(
                    "{} does not publish a model list. Type a model name instead.",
                    provider.label
                ));
            } else {
                provider.models_url.to_string()
            };
            fetch_openai_models(&client, &url, key, provider.label)
        }
    }
}

fn fetch_gemini_models(
    client: &reqwest::blocking::Client,
    key: &str,
) -> Result<Vec<String>, String> {
    let mut collected = Vec::new();
    let mut seen = HashSet::new();
    let mut page_token: Option<String> = None;
    for _ in 0..3 {
        let mut url =
            String::from("https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000");
        if let Some(token) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&urlencode(token));
        }
        let resp = client
            .get(&url)
            .header("x-goog-api-key", key)
            .send()
            .map_err(|e| format!("Could not reach Gemini: {e}"))?;
        let status = resp.status();
        let body = resp
            .text()
            .map_err(|e| format!("Could not read Gemini's response: {e}"))?;
        if !status.is_success() {
            return Err(format!(
                "Gemini returned {}: {}",
                status.as_u16(),
                body.chars().take(180).collect::<String>()
            ));
        }
        let data: Value =
            serde_json::from_str(&body).map_err(|e| format!("Gemini sent unreadable JSON: {e}"))?;
        let arr = data
            .get("models")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for obj in arr {
            let methods = obj.get("supportedGenerationMethods");
            let actions = obj.get("supportedActions");
            if methods.is_some_and(Value::is_array) || actions.is_some_and(Value::is_array) {
                let supports = methods
                    .and_then(Value::as_array)
                    .is_some_and(|a| a.iter().any(|v| v == "generateContent"))
                    || actions
                        .and_then(Value::as_array)
                        .is_some_and(|a| a.iter().any(|v| v == "generateContent"));
                if !supports {
                    continue;
                }
            }
            let Some(name) = obj.get("name").and_then(Value::as_str) else {
                continue;
            };
            let id = name.strip_prefix("models/").unwrap_or(name).trim();
            if !id.is_empty() && seen.insert(id.to_string()) {
                collected.push(id.to_string());
            }
        }
        page_token = data
            .get("nextPageToken")
            .and_then(Value::as_str)
            .map(str::to_string)
            .filter(|s| !s.is_empty());
        if page_token.is_none() {
            break;
        }
    }
    collected.sort();
    Ok(collected)
}

fn fetch_openai_models(
    client: &reqwest::blocking::Client,
    url: &str,
    key: &str,
    label: &str,
) -> Result<Vec<String>, String> {
    let resp = client
        .get(url)
        .header("Authorization", format!("Bearer {key}"))
        .send()
        .map_err(|e| format!("Could not reach {label}: {e}"))?;
    let status = resp.status();
    let body = resp
        .text()
        .map_err(|e| format!("Could not read {label}'s response: {e}"))?;
    if !status.is_success() {
        return Err(format!(
            "{label} returned {}: {}",
            status.as_u16(),
            body.chars().take(180).collect::<String>()
        ));
    }
    let data: Value =
        serde_json::from_str(&body).map_err(|e| format!("{label} sent unreadable JSON: {e}"))?;
    let arr = data
        .get("data")
        .or_else(|| data.get("models"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    for obj in arr {
        let id = obj
            .get("id")
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .trim_start_matches("models/");
        if id.is_empty() || !seen.insert(id.to_string()) || !crate::providers::is_chat_model(id) {
            continue;
        }
        ids.push(id.to_string());
    }
    if ids.is_empty() {
        return Err(format!("{label} did not list any usable models."));
    }
    ids.sort_by_key(|id| id.to_ascii_lowercase());
    Ok(ids)
}
