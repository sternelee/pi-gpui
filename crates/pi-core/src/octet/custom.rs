//! Custom providers declared in octet's own registry file.
//!
//! `~/.octet/credentials/custom.json` is octet's format and octet's reader is
//! private to `octet-coding-agent`, but the file format is documented in
//! `docs/providers.md` and the catalog types that result are public
//! (`octet_ai::{CatalogConfig, EndpointConfig, ModelConfig}`). So the app reads
//! the file with a shape of its own and builds catalog entries through
//! octet-ai's public builder, which validates them exactly as octet would: an
//! entry this module accepts behaves the same in `octet` and in this app.
//!
//! Endpoint ids follow octet's scheme (`custom-provider-<len>-<key>`, and
//! `custom-openai` for the legacy single provider) so a model id means the same
//! thing in both frontends. Model ids are `custom/<provider>/<api name>`, which
//! is what the picker shows and what a session records.

use std::collections::BTreeMap;
use std::path::PathBuf;

use octet_ai::types::ReasoningOptions;
use octet_ai::{
    AuthConfig, Capabilities, CatalogConfig, EndpointConfig, EndpointId, ModelConfig, ModelCatalog,
    ModelId, ModelLimits, Modality, ModalitySet, OpenAiChatReasoningMode, Protocol,
    ReasoningCapability, ReasoningControl,
};
use serde::Deserialize;

/// The variable a literal `api_key` in the registry is read from: the file's
/// own key is not put in the environment, so the sign-in page is where a key
/// belongs when one is needed.
const LITERAL_KEY_VAR: &str = "OCTET_CUSTOM_API_KEY";

/// Where octet keeps the registry, under the home directory.
fn path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join(".octet")
            .join("credentials")
            .join("custom.json")
    })
}

/// The file's own shape. Only the fields the catalog needs; everything else is
/// ignored rather than rejected, so a newer octet writing extra keys still
/// reads here.
#[derive(Debug, Default, Deserialize)]
struct Registry {
    /// The registry's format version; the pre-registry file had none.
    #[serde(default)]
    version: u32,
    #[serde(default)]
    providers: BTreeMap<String, Provider>,
}

#[derive(Debug, Default, Deserialize)]
struct Provider {
    #[serde(default)]
    label: String,
    #[serde(default)]
    base_url: String,
    /// Wire protocol: chat completions when omitted.
    #[serde(default)]
    api: Option<String>,
    #[serde(default)]
    api_key_env: Option<String>,
    #[serde(default)]
    auth: Option<Auth>,
    #[serde(default)]
    models: Vec<Model>,
    /// The legacy single-provider object names its model here instead.
    #[serde(default)]
    api_name: String,
    /// A literal key. Accepted for compatibility with octet's legacy shape;
    /// the sign-in page is the preferred place for a key, so this is only
    /// forwarded when present.
    #[serde(default)]
    api_key: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Auth {
    None,
    BearerEnv { var: String },
}

#[derive(Debug, Default, Deserialize)]
struct Model {
    #[serde(default)]
    api_name: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    context_window: u64,
    #[serde(default)]
    max_output_tokens: u64,
    #[serde(default)]
    tools: bool,
    #[serde(default)]
    parallel_tool_calls: bool,
    #[serde(default)]
    vision: bool,
    #[serde(default)]
    structured_output: bool,
    #[serde(default)]
    reasoning: bool,
    #[serde(default)]
    reasoning_values: Vec<String>,
    #[serde(default)]
    reasoning_default: Option<String>,
    /// Rates in microdollars per million tokens, as octet's registry stores
    /// them. A hand-written file in pi's format uses dollars, which
    /// [`Pricing_`] converts.
    #[serde(default)]
    pricing: Option<Pricing_>,
}

#[derive(Debug, Default, Deserialize)]
struct Pricing_ {
    #[serde(default)]
    input: f64,
    #[serde(default)]
    output: f64,
    #[serde(default, rename = "cacheRead", alias = "cache_read")]
    cache_read: f64,
    #[serde(default, rename = "cacheWrite", alias = "cache_write_5m")]
    cache_write: f64,
}

/// What one custom provider contributes to the picker.
#[derive(Clone, Debug, PartialEq)]
pub struct Custom {
    /// The endpoint id octet uses for it.
    pub endpoint: String,
    /// The provider's display name.
    pub label: String,
    pub models: Vec<CustomModel_>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CustomModel_ {
    pub id: String,
    pub name: String,
    pub context_window: u64,
    /// The environment variable that holds its key, when it names one.
    pub needs: Option<String>,
}

/// Every custom provider in the registry, or an empty list when there is no
/// readable file. A malformed file is an error rather than silence: a typo in
/// it should not look like "no custom providers".
/// The same read, from a named file. Tests use it so they never touch `HOME`,
/// which is process-wide and would be seen by every other test at once.
pub fn read_at(path: &std::path::Path) -> Result<Vec<Custom>, String> {
    let path = path.to_path_buf();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let registry: Registry =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    // The pre-registry format was one provider object at the top level: no
    // version, and no `providers` map.
    let legacy_format = registry.providers.is_empty() && registry.version == 0;
    let mut custom = Vec::new();
    for (key, provider) in registry.providers {
        custom.push(single(&key, &provider));
    }
    if legacy_format {
        let legacy: Provider = serde_json::from_str(&text)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if !legacy.base_url.is_empty() {
            custom.push(single("custom-openai", &legacy));
        }
    }
    Ok(custom)
}

fn single(key: &str, provider: &Provider) -> Custom {
    let endpoint = endpoint_id(key);
    let label = if provider.label.is_empty() {
        key.to_string()
    } else {
        provider.label.clone()
    };
    let needs = key_variable(provider);
    // The legacy single-provider object names its one model at the top level
    // instead of listing it.
    let legacy;
    let declared: &[Model] = if provider.models.is_empty() && !provider.api_name.is_empty() {
        legacy = vec![Model {
            api_name: provider.api_name.clone(),
            ..Model::default()
        }];
        &legacy
    } else {
        &provider.models
    };
    let models = declared
        .iter()
        .filter(|model| !model.api_name.is_empty())
        .map(|model| custom_model(key, provider, model, needs.clone()))
        .collect();
    Custom {
        endpoint,
        label,
        models,
    }
}

/// Every environment variable a `bearer_env` credential in the custom
/// registry names. The app imports them from the login shell at startup: an
/// app opened from Finder does not inherit `.zshrc`, so without this a key the
/// user exported there looks unset.
pub fn credential_variables() -> Vec<String> {
    let Some(path) = path() else {
        return Vec::new();
    };
    let Ok(custom) = read_at(&path) else {
        return Vec::new();
    };
    custom
        .iter()
        .flat_map(|entry| entry.models.iter())
        .filter_map(|model| model.needs.clone())
        .filter(|var| !var.is_empty())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// The variable that holds this provider's key, when its config names one.
fn key_variable(provider: &Provider) -> Option<String> {
    match &provider.auth {
        Some(Auth::BearerEnv { var }) => Some(var.clone()),
        Some(Auth::None) => None,
        None => provider
            .api_key_env
            .clone()
            .filter(|var| !var.is_empty())
            .or_else(|| (!provider.api_key.is_empty()).then(|| LITERAL_KEY_VAR.to_string())),
    }
}

fn custom_model(
    key: &str,
    provider: &Provider,
    model: &Model,
    needs: Option<String>,
) -> CustomModel_ {
    let _ = provider;
    CustomModel_ {
        id: format!("custom/{key}/{}", model.api_name),
        name: model
            .display_name
            .clone()
            .unwrap_or_else(|| model.api_name.clone()),
        context_window: nonzero(model.context_window, 128_000),
        needs,
    }
}

/// octet's endpoint id: length-framed after `custom-provider-`, with the
/// legacy alias kept for the original single-endpoint form.
pub fn endpoint_id(key: &str) -> String {
    if key == "custom-openai" {
        "custom-openai".to_string()
    } else {
        format!("custom-provider-{}-{key}", key.len())
    }
}

/// The catalog entries for every custom provider, ready for
/// `ModelCatalog::from_config`. `auto_discover` is not honoured: discovery is a
/// network call at startup, and only declared models are offered here.
fn catalog_config(custom: &[Custom], providers: &BTreeMap<String, Provider>) -> CatalogConfig {
    let mut endpoints = Vec::new();
    let mut models = Vec::new();
    for entry in custom {
        let Some(provider) = providers.get(&entry.endpoint) else {
            continue;
        };
        endpoints.push(endpoint_config(&entry.endpoint, provider));
        let key = provider_key(&entry.endpoint);
        for model in &provider.models {
            if model.api_name.is_empty() {
                continue;
            }
            models.push(model_config(&entry.endpoint, &key, provider, model));
        }
    }
    CatalogConfig { endpoints, models }
}

fn providers_at(path: &std::path::Path) -> Result<BTreeMap<String, Provider>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BTreeMap::new())
        }
        Err(error) => return Err(format!("{}: {error}", path.display())),
    };
    let registry: Registry =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(registry
        .providers
        .into_iter()
        .map(|(key, provider)| (endpoint_id(&key), provider))
        .collect())
}

fn endpoint_config(id: &str, provider: &Provider) -> EndpointConfig {
    EndpointConfig {
        id: EndpointId(id.to_string()),
        // octet requires a trailing slash; a hand-written file often leaves it
        // off, and the catalog rejects a URL without it.
        base_url: base_url(&provider.base_url),
        auth: auth_config(provider),
        default_headers: BTreeMap::new(),
        transport: octet_ai::EndpointTransport::Http,
        runtime: Default::default(),
        timeout_secs: 600,
    }
}

/// A base URL the catalog accepts: absolute, and ending with a slash, which
/// octet requires and a hand-written file often omits. A URL that cannot be
/// parsed falls back to a local placeholder the catalog then rejects, so the
/// error names the provider instead of panicking here.
fn base_url(raw: &str) -> url::Url {
    let trimmed = raw.trim();
    let with_slash = if trimmed.ends_with('/') {
        trimmed.to_string()
    } else {
        format!("{trimmed}/")
    };
    url::Url::parse(&with_slash)
        .or_else(|_| url::Url::parse("http://invalid.local/"))
        .expect("a constant URL")
}

fn auth_config(provider: &Provider) -> AuthConfig {
    match &provider.auth {
        Some(Auth::None) => AuthConfig::None,
        Some(Auth::BearerEnv { var }) => AuthConfig::BearerEnv { var: var.clone() },
        None => match &provider.api_key_env {
            Some(var) if !var.is_empty() => AuthConfig::BearerEnv { var: var.clone() },
            // A literal key falls back to a fixed variable name, which the
            // sign-in page can fill instead of keeping a secret in this file.
            _ if !provider.api_key.is_empty() => AuthConfig::BearerEnv {
                var: LITERAL_KEY_VAR.to_string(),
            },
            _ => AuthConfig::None,
        },
    }
}

fn model_config(endpoint: &str, key: &str, provider: &Provider, model: &Model) -> ModelConfig {
    let protocol = match provider.api.as_deref() {
        Some("openai-responses") => Protocol::OpenAiResponses,
        Some("anthropic-messages") => Protocol::AnthropicMessages,
        _ => Protocol::OpenAiChat,
    };
    // An empty set means text-only in the catalog, which is what a model
    // declared without `vision` accepts.
    let input = if model.vision {
        ModalitySet::none().with(Modality::Image)
    } else {
        ModalitySet::none()
    };
    ModelConfig {
        id: ModelId(format!("custom/{key}/{}", model.api_name)),
        endpoint: EndpointId(endpoint.to_string()),
        api_name: model.api_name.clone(),
        display_name: model.display_name.clone(),
        protocol,
        capabilities: Capabilities {
            responses_features: Default::default(),
            input_modalities: input,
            output_modalities: ModalitySet::none(),
            tools: model.tools,
            parallel_tool_calls: model.parallel_tool_calls,
            reasoning: reasoning_capability(model),
            responses_lite: false,
            agent_delegation: None,
            structured_output: model.structured_output,
            deferred_tool_loading: false,
        },
        limits: ModelLimits {
            context_window: nonzero(model.context_window, 128_000),
            max_output_tokens: nonzero(model.max_output_tokens, 8192),
        },
        pricing: model.pricing.as_ref().map(pricing),
        cache: Default::default(),
        preset: Default::default(),
    }
}

/// The key a model id carries, recovered from its endpoint id.
fn provider_key(endpoint: &str) -> String {
    endpoint
        .strip_prefix("custom-provider-")
        .and_then(|rest| rest.split_once('-'))
        .map(|(_, key)| key.to_string())
        .unwrap_or_else(|| "custom-openai".to_string())
}

fn reasoning_capability(model: &Model) -> Option<ReasoningCapability> {
    if !model.reasoning {
        return None;
    }
    // No declared selectors: octet's documented effort range applies.
    let options = (!model.reasoning_values.is_empty()).then(|| ReasoningOptions {
        values: model.reasoning_values.clone(),
        default: model.reasoning_default.clone(),
    });
    // The selectors decide the control: `none`/`default`/`on` describe a
    // toggle, while `low`..`max` describe effort. A catalog entry whose control
    // disagrees with its own list is rejected, so the shape is read from the
    // values rather than assumed.
    let toggles_only = options.as_ref().is_some_and(|options| {
        options
            .values
            .iter()
            .all(|value| matches!(value.as_str(), "none" | "off" | "default" | "on"))
    });
    // The declared values also fix the range octet validates them against:
    // every effort selector must sit between `min_effort` and `max_effort`, so
    // a model that offers `max` needs a ceiling of `max`, not a fixed `High`.
    let (min_effort, max_effort) = match &options {
        Some(options) => (
            options
                .values
                .iter()
                .filter_map(|value| effort(value))
                .min()
                .unwrap_or(octet_ai::ReasoningEffort::Minimal),
            options
                .values
                .iter()
                .filter_map(|value| effort(value))
                .max()
                .unwrap_or(octet_ai::ReasoningEffort::High),
        ),
        None => (
            octet_ai::ReasoningEffort::Minimal,
            octet_ai::ReasoningEffort::High,
        ),
    };
    Some(ReasoningCapability {
        options,
        control: if toggles_only {
            ReasoningControl::Toggle
        } else {
            ReasoningControl::Effort
        },
        exposes_text: true,
        preserves_state: true,
        effort_budgets: None,
        openai_chat_mode: OpenAiChatReasoningMode::default(),
        min_effort,
        max_effort,
    })
}

/// A selector's effort, for the range a capability declares. `none`, `off`,
/// `on` and `default` are toggle values, not efforts.
fn effort(value: &str) -> Option<octet_ai::ReasoningEffort> {
    use octet_ai::ReasoningEffort;
    Some(match value {
        "minimal" | "min" => ReasoningEffort::Minimal,
        "low" => ReasoningEffort::Low,
        "medium" | "med" => ReasoningEffort::Medium,
        "high" => ReasoningEffort::High,
        "xhigh" | "x-high" | "extra_high" => ReasoningEffort::Xhigh,
        "max" | "ultra" => ReasoningEffort::Max,
        _ => return None,
    })
}

/// A model's declared rates as octet wants them.
///
/// A registry entry conventionally writes dollars per million tokens (`1.19`)
/// while the catalog takes microdollars per million; a value large enough to be
/// microdollars already (a thousand or more) is taken as such, so both spellings
/// land on the same number. A declared block is honoured even when it is all
/// zero: that is how a local model says "free" rather than "unpriced".
fn pricing(rates: &Pricing_) -> octet_ai::Pricing {
    let micro = |usd_per_million: f64| -> u64 {
        if usd_per_million <= 0. {
            return 0;
        }
        if usd_per_million >= 1_000. {
            usd_per_million.round() as u64
        } else {
            (usd_per_million * 1_000_000.).round() as u64
        }
    };
    octet_ai::Pricing {
        input: octet_ai::TokenRate(micro(rates.input)),
        output: octet_ai::TokenRate(micro(rates.output)),
        cache_read: octet_ai::TokenRate(micro(rates.cache_read)),
        cache_write_5m: octet_ai::TokenRate(micro(rates.cache_write)),
        cache_write_1h: None,
        reasoning: None,
        tiers: Vec::new(),
        windows: Default::default(),
    }
}

fn nonzero(value: u64, fallback: u64) -> u64 {
    if value == 0 { fallback } else { value }
}

/// octet's built-in catalog with the custom providers merged in. `None` when
/// the registry has no custom provider, so callers keep the plain catalog.
pub fn catalog() -> Result<Option<ModelCatalog>, String> {
    match path() {
        Some(path) => catalog_at(&path),
        None => Ok(None),
    }
}

fn catalog_at(path: &std::path::Path) -> Result<Option<ModelCatalog>, String> {
    let custom = read_at(path)?;
    if custom.is_empty() {
        return Ok(None);
    }
    let providers = providers_at(path)?;
    let mut config = catalog_config(&custom, &providers);
    // The built-in entries travel with the custom ones: callers resolve either
    // through the same catalog.
    let builtin = crate::octet::models::builtin_config()?;
    config.endpoints.extend(builtin.endpoints);
    config.models.extend(builtin.models);
    let mut catalog = ModelCatalog::from_config(config)
        .map_err(|error| format!("custom provider registry: {error}"))?;
    // The catalog has no label field in its configuration, so the names the
    // user wrote in the registry are attached here; without them the picker
    // would show `custom-provider-5-local`.
    for entry in &custom {
        catalog
            .set_endpoint_label(EndpointId(entry.endpoint.clone()), entry.label.clone())
            .map_err(|error| format!("custom provider registry: {error}"))?;
    }
    Ok(Some(catalog))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A registry file in a throwaway directory. Nothing touches `HOME`: it is
    /// process-wide, and other tests in this binary read it at the same time.
    fn registry_file(text: &str) -> (PathBuf, PathHandle) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let unique = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "pi-gpui-custom-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("custom.json");
        std::fs::write(&path, text).unwrap();
        (path.clone(), PathHandle(directory))
    }

    struct PathHandle(PathBuf);

    impl Drop for PathHandle {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn endpoint_ids_match_octets_scheme() {
        assert_eq!(endpoint_id("custom-openai"), "custom-openai");
        assert_eq!(endpoint_id("local"), "custom-provider-5-local");
        assert_eq!(provider_key(&endpoint_id("local")), "local");
        assert_eq!(provider_key("custom-openai"), "custom-openai");
    }

    #[test]
    fn a_missing_registry_file_means_no_custom_providers() {
        let path = std::env::temp_dir().join("pi-gpui-custom-never-written.json");
        assert_eq!(read_at(&path).unwrap(), Vec::new());
        assert!(catalog_at(&path).unwrap().is_none());
    }

    #[test]
    fn a_malformed_registry_is_an_error_not_an_empty_list() {
        let (path, _handle) = registry_file("{ not json");
        assert!(read_at(&path).is_err());
    }

    #[test]
    fn a_registry_provider_becomes_a_catalog_model() {
        let (path, _handle) = registry_file(
            r#"{
              "version": 1,
              "providers": {
                "local": {
                  "label": "Local Qwen",
                  "base_url": "http://127.0.0.1:8000/v1",
                  "auth": { "kind": "none" },
                  "models": [{
                    "api_name": "Qwen/Qwen3-Coder-Next",
                    "display_name": "Qwen3 Coder Next",
                    "context_window": 131072,
                    "max_output_tokens": 16384,
                    "tools": true,
                    "parallel_tool_calls": false,
                    "vision": false,
                    "structured_output": false,
                    "reasoning": true,
                    "reasoning_values": ["none", "default"],
                    "reasoning_default": "default"
                  }]
                },
                "home-server": {
                  "label": "Home Server",
                  "base_url": "http://192.168.1.20:8000/v1/",
                  "auth": { "kind": "bearer_env", "var": "HOME_SERVER_API_KEY" },
                  "models": [{ "api_name": "m1", "context_window": 8192 }]
                }
              }
            }"#,
        );

        let custom = read_at(&path).unwrap();
        assert_eq!(custom.len(), 2);

        // A missing trailing slash is fixed, under octet's own endpoint id.
        let config = catalog_config(&custom, &providers_at(&path).unwrap());
        let endpoint = config
            .endpoints
            .iter()
            .find(|endpoint| endpoint.id.0 == endpoint_id("local"))
            .expect("an endpoint for the provider");
        assert_eq!(endpoint.base_url.as_str(), "http://127.0.0.1:8000/v1/");

        // The model is reachable through octet's catalog with what was
        // declared: limits, tools, and the exact reasoning selectors.
        let catalog = catalog_at(&path).unwrap().expect("a merged catalog");
        let spec = catalog
            .models()
            .find(|spec| spec.id.0 == "custom/local/Qwen/Qwen3-Coder-Next")
            .expect("the declared model");
        assert_eq!(spec.limits.context_window, 131_072);
        assert_eq!(spec.limits.max_output_tokens, 16_384);
        assert!(spec.capabilities.tools);
        let reasoning = spec.capabilities.reasoning.as_ref().expect("reasoning");
        let options = reasoning.options.as_ref().expect("declared selectors");
        assert_eq!(options.values, ["none", "default"]);
        assert_eq!(options.default.as_deref(), Some("default"));
        // A toggle list is a toggle, not an effort range.
        assert_eq!(reasoning.control, ReasoningControl::Toggle);

        // What the picker would show: the provider's label, not its id.
        assert_eq!(
            catalog.endpoint_label(&EndpointId(endpoint_id("local"))),
            Some("Local Qwen")
        );

        // A model id the picker offers resolves to a model an agent can run.
        let model = catalog
            .resolve(&ModelId("custom/local/Qwen/Qwen3-Coder-Next".to_string()))
            .expect("a runnable model");
        assert_eq!(model.endpoint.base_url.as_str(), "http://127.0.0.1:8000/v1/");

        // The built-in providers are still there beside it.
        assert!(catalog.models().any(|spec| spec.id.0 == "claude-fable-5"));
    }

    #[test]
    fn a_list_that_reaches_max_is_a_valid_range() {
        // octet validates every effort selector against min/max_effort, so a
        // model that offers `max` needs a ceiling of `max`. A fixed `High` used
        // to reject exactly this list.
        let (path, _handle) = registry_file(
            r#"{
              "version": 1,
              "providers": {
                "magpie": {
                  "label": "magpie",
                  "base_url": "http://127.0.0.1:3425/v1/",
                  "auth": { "kind": "bearer_env", "var": "MAGPIE_API_KEY" },
                  "models": [{
                    "api_name": "auto/glm-5.3",
                    "display_name": "GLM-5.3",
                    "context_window": 1000000,
                    "max_output_tokens": 131072,
                    "tools": true,
                    "vision": true,
                    "reasoning": true,
                    "reasoning_values": ["low", "high", "max"],
                    "pricing": { "input": 1.19516, "output": 4.18306, "cacheRead": 0.29879 }
                  }]
                }
              }
            }"#,
        );
        let catalog = catalog_at(&path).unwrap().expect("a merged catalog");
        let spec = catalog
            .models()
            .find(|spec| spec.id.0 == "custom/magpie/auto/glm-5.3")
            .expect("the declared model");
        let reasoning = spec.capabilities.reasoning.as_ref().expect("reasoning");
        assert_eq!(reasoning.control, ReasoningControl::Effort);
        assert_eq!(reasoning.max_effort, octet_ai::ReasoningEffort::Max);
        assert_eq!(reasoning.min_effort, octet_ai::ReasoningEffort::Low);
        let options = reasoning.options.as_ref().expect("selectors");
        assert_eq!(options.values, ["low", "high", "max"]);

        // Dollars per million became microdollars per million.
        let pricing = spec.pricing.as_ref().expect("pricing");
        assert_eq!(pricing.input.0, 1_195_160);
        assert_eq!(pricing.output.0, 4_183_060);
        assert_eq!(pricing.cache_read.0, 298_790);
    }

    #[test]
    fn an_effort_list_stays_an_effort_list() {
        let (path, _handle) = registry_file(
            r#"{
              "version": 1,
              "providers": {
                "gateway": {
                  "label": "Gateway",
                  "base_url": "http://127.0.0.1:4000/v1/",
                  "auth": { "kind": "none" },
                  "models": [{
                    "api_name": "thinker",
                    "reasoning": true,
                    "reasoning_values": ["low", "medium", "high"]
                  }]
                }
              }
            }"#,
        );
        let catalog = catalog_at(&path).unwrap().expect("a merged catalog");
        let spec = catalog
            .models()
            .find(|spec| spec.id.0 == "custom/gateway/thinker")
            .expect("the declared model");
        let reasoning = spec.capabilities.reasoning.as_ref().expect("reasoning");
        assert_eq!(reasoning.control, ReasoningControl::Effort);
        assert_eq!(spec.limits.context_window, 128_000);
    }

    #[test]
    fn a_provider_key_variable_reaches_the_picker() {
        let (path, _handle) = registry_file(
            r#"{
              "version": 1,
              "providers": {
                "home-server": {
                  "label": "Home Server",
                  "base_url": "http://192.168.1.20:8000/v1/",
                  "auth": { "kind": "bearer_env", "var": "HOME_SERVER_API_KEY" },
                  "models": [{ "api_name": "m1" }]
                }
              }
            }"#,
        );
        let custom = read_at(&path).unwrap();
        assert_eq!(custom[0].models[0].needs.as_deref(), Some("HOME_SERVER_API_KEY"));
        assert_eq!(custom[0].models[0].id, "custom/home-server/m1");
        assert_eq!(custom[0].label, "Home Server");
    }

    #[test]
    fn the_legacy_single_provider_object_still_reads() {
        let (path, _handle) = registry_file(
            r#"{
              "base_url": "http://127.0.0.1:9999/v1/",
              "api_key": "sk-literal",
              "api_name": "legacy-model"
            }"#,
        );
        let custom = read_at(&path).unwrap();
        assert_eq!(custom.len(), 1);
        assert_eq!(custom[0].endpoint, "custom-openai");
        // A literal key is read from a variable the sign-in page can fill,
        // never copied into the process environment from the file.
        assert_eq!(custom[0].models[0].needs.as_deref(), Some(LITERAL_KEY_VAR));
    }
}


