//! Model tier configuration and reference parsing (`"adapter/model"`).

use serde::Deserialize;

/// How many attempts a transient provider error gets when `[model] max_retries` is unset.
const DEFAULT_RETRIES: u32 = 3;
/// Default completion token allowance when `[model] max_tokens` is unset.
const DEFAULT_MAX_TOKENS: u32 = 16_000;

/// A validated `"adapter/model"` reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRef {
    pub adapter: String,
    pub model: String,
}

impl ModelRef {
    /// Parse `"adapter/model"` strictly, requiring a valid adapter id and non-empty model id.
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let Some((a, m)) = trimmed.split_once('/') else {
            return Err(format!("{raw:?} must be \"adapter/model\""));
        };
        let adapter = a.trim();
        let model = m.trim();
        if adapter.is_empty() || model.is_empty() {
            return Err(format!("{raw:?} must be \"adapter/model\""));
        }
        if !crate::adapters::valid_adapter_id(adapter) {
            return Err(format!("invalid adapter id {adapter:?} in {raw:?}"));
        }
        Ok(ModelRef { adapter: adapter.to_string(), model: model.to_string() })
    }

    pub fn into_pair(self) -> (String, String) {
        (self.adapter, self.model)
    }
}

/// Model tiers configured under `[model]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelTier {
    Primary,
    Fast,
    Nano,
    Local,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Model {
    pub adapter: String,
    pub name: String,
    #[serde(default = "default_retries")]
    pub max_retries: u32,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    /// Optional fallback models (`"adapter/model"`) tried in order when the
    /// primary provider is unavailable or over its usage limit after retries.
    #[serde(default)]
    pub fallbacks: Vec<String>,
    /// Optional fast tier model (`"adapter/model"`) used for sub-agents,
    /// routine driving, browser loops, and `auto_review` when no independent
    /// reviewer is configured.
    #[serde(default)]
    pub fast: Option<String>,
    /// Optional ultra-fast/low-cost tier (`"adapter/model"`) used for
    /// reasoning-level selection, ambient watch triage, memory extraction,
    /// and envelope target extraction. Falls back to `fast`/`worker`.
    #[serde(default)]
    pub nano: Option<String>,
    /// Optional local zero-egress model (`"adapter/model"`, e.g. vLLM/SGLang).
    #[serde(default)]
    pub local: Option<String>,
    /// Legacy alias for `fast`: optional fast worker model (`"adapter/model"`).
    #[serde(default)]
    pub worker: Option<String>,
}

impl Model {
    /// Resolve the fast tier (`fast` if set, otherwise legacy `worker`).
    pub fn fast_model(&self) -> Option<(String, String)> {
        self.parse_optional(self.fast.as_deref()).or_else(|| self.parse_optional(self.worker.as_deref()))
    }

    /// Resolve the nano tier (`nano` -> `fast` -> `worker`).
    pub fn nano_model(&self) -> Option<(String, String)> {
        self.parse_optional(self.nano.as_deref()).or_else(|| self.fast_model())
    }

    /// Resolve the local zero-egress tier if configured.
    pub fn local_model(&self) -> Option<(String, String)> {
        self.parse_optional(self.local.as_deref())
    }

    /// Resolve a specific tier (falling back appropriately to fast/primary).
    pub fn tier_model(&self, tier: ModelTier) -> Option<(String, String)> {
        match tier {
            ModelTier::Primary => Some((self.adapter.clone(), self.name.clone())),
            ModelTier::Fast => self.fast_model(),
            ModelTier::Nano => self.nano_model(),
            ModelTier::Local => self.local_model(),
        }
    }

    /// Backward-compatible alias for `fast_model()`.
    pub fn worker_model(&self) -> Option<(String, String)> {
        self.fast_model()
    }

    /// Every optional tier ref configured on `[model]` along with its TOML field name.
    pub fn configured_tier_refs(&self) -> [(&'static str, Option<&str>); 4] {
        [("fast", self.fast.as_deref()), ("nano", self.nano.as_deref()), ("local", self.local.as_deref()), ("worker", self.worker.as_deref())]
    }

    fn parse_optional(&self, raw: Option<&str>) -> Option<(String, String)> {
        let raw = raw?.trim();
        let (a, m) = raw.split_once('/')?;
        let a = a.trim();
        let m = m.trim();
        (!a.is_empty() && !m.is_empty()).then(|| (a.to_string(), m.to_string()))
    }
}

fn default_retries() -> u32 {
    DEFAULT_RETRIES
}

fn default_max_tokens() -> u32 {
    DEFAULT_MAX_TOKENS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_model() -> Model {
        Model {
            adapter: "anthropic".into(),
            name: "claude-opus-4-6".into(),
            max_retries: 3,
            max_tokens: 16000,
            fallbacks: vec![],
            fast: None,
            nano: None,
            local: None,
            worker: None,
        }
    }

    #[test]
    fn model_ref_parses_strictly() {
        assert_eq!(ModelRef::parse("gemini/gemini-2.5-flash").unwrap().into_pair(), ("gemini".into(), "gemini-2.5-flash".into()));
        assert_eq!(ModelRef::parse(" open_1 / models/gemini-2.5-flash ").unwrap().into_pair(), ("open_1".into(), "models/gemini-2.5-flash".into()));
        for bad in ["", "gpt", "/model", "adapter/", "../bad/m", "BadId/m"] {
            assert!(ModelRef::parse(bad).is_err(), "expected error for {bad:?}");
        }
    }

    #[test]
    fn model_tiers_resolve_with_worker_backward_compat() {
        let mut m = base_model();
        m.worker = Some("anthropic/claude-haiku-4-5".into());
        assert_eq!(m.fast_model(), Some(("anthropic".into(), "claude-haiku-4-5".into())));
        assert_eq!(m.worker_model(), Some(("anthropic".into(), "claude-haiku-4-5".into())));
        assert_eq!(m.nano_model(), Some(("anthropic".into(), "claude-haiku-4-5".into())));

        m.fast = Some("gemini/gemini-2.5-flash".into());
        m.nano = Some("gemini/gemini-2.5-flash-lite".into());
        m.local = Some("vllm/qwen-32b".into());
        assert_eq!(m.fast_model(), Some(("gemini".into(), "gemini-2.5-flash".into())));
        assert_eq!(m.nano_model(), Some(("gemini".into(), "gemini-2.5-flash-lite".into())));
        assert_eq!(m.local_model(), Some(("vllm".into(), "qwen-32b".into())));
    }
}
