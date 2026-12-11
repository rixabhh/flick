//! The services Flick can talk to.
//!
//! Every entry is a provider that hands out API keys to individual developers,
//! most of them with a free tier. Providers that speak the OpenAI protocol only
//! differ by base URL and default model, so the catalog keeps them in one table.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiStyle {
    Gemini,
    OpenAi,
}

pub struct Provider {
    pub id: &'static str,
    pub label: &'static str,
    pub style: ApiStyle,
    /// Base URL for chat requests. Custom endpoints are supplied by the user.
    pub base_url: &'static str,
    /// Full URL that returns the model catalog, when the provider exposes one.
    pub models_url: &'static str,
    pub default_model: &'static str,
    pub signup_url: &'static str,
    /// One short line about the free tier, shown under the picker.
    pub note: &'static str,
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        id: "gemini",
        label: "Google Gemini",
        style: ApiStyle::Gemini,
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        models_url: "https://generativelanguage.googleapis.com/v1beta/models",
        default_model: "gemini-3.5-flash-lite",
        signup_url: "https://aistudio.google.com/apikey",
        note: "Free tier with generous daily limits.",
    },
    Provider {
        id: "groq",
        label: "Groq",
        style: ApiStyle::OpenAi,
        base_url: "https://api.groq.com/openai/v1",
        models_url: "https://api.groq.com/openai/v1/models",
        default_model: "openai/gpt-oss-120b",
        signup_url: "https://console.groq.com/keys",
        note: "Free tier with very fast inference.",
    },
    Provider {
        id: "openrouter",
        label: "OpenRouter",
        style: ApiStyle::OpenAi,
        base_url: "https://openrouter.ai/api/v1",
        models_url: "https://openrouter.ai/api/v1/models",
        default_model: "openrouter/auto",
        signup_url: "https://openrouter.ai/keys",
        note: "Many free models. Look for the :free suffix.",
    },
    Provider {
        id: "nvidia",
        label: "NVIDIA NIM",
        style: ApiStyle::OpenAi,
        base_url: "https://integrate.api.nvidia.com/v1",
        models_url: "https://integrate.api.nvidia.com/v1/models",
        default_model: "meta/llama-3.3-70b-instruct",
        signup_url: "https://build.nvidia.com",
        note: "Free API credits on NVIDIA Build.",
    },
    Provider {
        id: "opencode",
        label: "OpenCode Zen",
        style: ApiStyle::OpenAi,
        base_url: "https://opencode.ai/zen/v1",
        models_url: "https://opencode.ai/zen/v1/models",
        default_model: "grok-code",
        signup_url: "https://opencode.ai/zen",
        note: "Curated models for coding agents.",
    },
    Provider {
        id: "cerebras",
        label: "Cerebras",
        style: ApiStyle::OpenAi,
        base_url: "https://api.cerebras.ai/v1",
        models_url: "https://api.cerebras.ai/v1/models",
        default_model: "llama-3.3-70b",
        signup_url: "https://cloud.cerebras.ai",
        note: "Free developer tier with fast inference.",
    },
    Provider {
        id: "mistral",
        label: "Mistral",
        style: ApiStyle::OpenAi,
        base_url: "https://api.mistral.ai/v1",
        models_url: "https://api.mistral.ai/v1/models",
        default_model: "mistral-small-latest",
        signup_url: "https://console.mistral.ai/api-keys",
        note: "Free experiment tier available.",
    },
    Provider {
        id: "sambanova",
        label: "SambaNova",
        style: ApiStyle::OpenAi,
        base_url: "https://api.sambanova.ai/v1",
        models_url: "https://api.sambanova.ai/v1/models",
        default_model: "Meta-Llama-3.3-70B-Instruct",
        signup_url: "https://cloud.sambanova.ai",
        note: "Free developer tier.",
    },
    Provider {
        id: "huggingface",
        label: "Hugging Face",
        style: ApiStyle::OpenAi,
        base_url: "https://router.huggingface.co/v1",
        models_url: "https://router.huggingface.co/v1/models",
        default_model: "meta-llama/Llama-3.3-70B-Instruct",
        signup_url: "https://huggingface.co/settings/tokens",
        note: "Free monthly inference credits.",
    },
    Provider {
        id: "together",
        label: "Together AI",
        style: ApiStyle::OpenAi,
        base_url: "https://api.together.xyz/v1",
        models_url: "https://api.together.xyz/v1/models",
        default_model: "meta-llama/Llama-3.3-70B-Instruct-Turbo-Free",
        signup_url: "https://api.together.ai/settings/api-keys",
        note: "A few models have free endpoints.",
    },
    Provider {
        id: "custom",
        label: "Custom endpoint",
        style: ApiStyle::OpenAi,
        base_url: "",
        models_url: "",
        default_model: "",
        signup_url: "",
        note: "Any OpenAI-compatible endpoint you already have.",
    },
];

pub fn all() -> &'static [Provider] {
    PROVIDERS
}

pub fn by_id(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

pub fn index_of(id: &str) -> usize {
    PROVIDERS
        .iter()
        .position(|p| p.id == id)
        .unwrap_or(0)
}

pub fn is_known(id: &str) -> bool {
    by_id(id).is_some()
}

pub fn default_model_for(id: &str) -> &'static str {
    by_id(id).map(|p| p.default_model).unwrap_or("")
}

/// True when the provider needs the user to supply an endpoint URL.
pub fn needs_endpoint(id: &str) -> bool {
    id == "custom"
}

/// Model ids that are clearly not useful for rewriting text.
pub fn is_chat_model(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    const NOISE: [&str; 11] = [
        "embed",
        "whisper",
        "tts",
        "guard",
        "moderation",
        "rerank",
        "stable-diffusion",
        "sdxl",
        "dall-e",
        "playai",
        "orpheus",
    ];
    !NOISE.iter().any(|needle| lower.contains(needle))
}
