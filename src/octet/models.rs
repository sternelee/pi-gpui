//! octet's own model catalog and settings, for the picker.
//!
//! The catalog is the one compiled into `octet-ai` (octet's bundled snapshot);
//! the default model is the `model` key of octet's `~/.octet/config.toml`. A
//! provider signed in through `octet --login` keeps its credential in octet's
//! own store, which this app does not read: a model whose endpoint needs an
//! environment variable that is missing is marked so, and the run itself is the
//! final word on whether a credential works.

use std::path::PathBuf;

use octet_ai::{Auth, EndpointId, Model, ModelCatalog, ModelId};

/// One row of the model picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// The model id, as octet names it.
    pub id: String,
    pub name: String,
    /// The endpoint (provider) id.
    pub provider: String,
    /// The endpoint's display name: a custom provider's label, else its id.
    pub provider_label: String,
    pub context_window: u64,
    /// False when the provider's credential is visibly missing.
    pub available: bool,
    /// The environment variable that would make it available.
    pub needs: Option<String>,
}

/// octet's bundled catalog.
/// octet's built-in catalog with the custom providers from its registry file
/// merged in, so a model the user declared resolves like any other.
pub fn catalog() -> Result<ModelCatalog, String> {
    if let Some(catalog) = super::custom::catalog()? {
        return Ok(catalog);
    }
    ModelCatalog::builtin().map_err(|error| format!("octet's model catalog: {error}"))
}

/// The built-in catalog's own entries, for merging with a custom registry.
///
/// A resolved `ModelCatalog` cannot be turned back into configuration, but its
/// models and their endpoints are public, which is everything a config needs.
pub fn builtin_config() -> Result<octet_ai::CatalogConfig, String> {
    let catalog =
        ModelCatalog::builtin().map_err(|error| format!("octet's model catalog: {error}"))?;
    let mut endpoints = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut models = Vec::new();
    for spec in catalog.models() {
        if seen.insert(spec.endpoint.0.clone())
            && let Some(endpoint) = catalog.endpoint(&spec.endpoint)
        {
            endpoints.push(octet_ai::EndpointConfig {
                id: endpoint.id.clone(),
                base_url: endpoint.base_url.clone(),
                auth: auth_config(&endpoint.auth),
                default_headers: endpoint
                    .default_headers
                    .iter()
                    .filter_map(|(name, value)| {
                        Some((name.to_string(), value.to_str().ok()?.to_string()))
                    })
                    .collect(),
                transport: endpoint.transport,
                runtime: endpoint.runtime,
                timeout_secs: endpoint.timeout.as_secs(),
            });
        }
        models.push(octet_ai::ModelConfig {
            id: spec.id.clone(),
            endpoint: spec.endpoint.clone(),
            api_name: spec.api_name.clone(),
            display_name: spec.display_name.clone(),
            protocol: spec.protocol,
            capabilities: spec.capabilities.clone(),
            limits: spec.limits,
            pricing: spec.pricing.clone(),
            cache: spec.cache.clone(),
            preset: spec.preset.clone(),
        });
    }
    Ok(octet_ai::CatalogConfig { endpoints, models })
}

/// The serializable form of an endpoint's auth strategy. The built-in catalog
/// only uses the env-backed ones; a dynamically resolved credential has no
/// configuration equivalent and is reported as unauthenticated.
/// Every environment variable the model catalog's credentials read: octet's
/// built-in providers plus the custom registry. The app imports these from the
/// login shell at startup, because an app opened from Finder never sees
/// `.zshrc`.
pub fn credential_variables() -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    if let Ok(catalog) = catalog() {
        let mut seen = std::collections::BTreeSet::new();
        for spec in catalog.models() {
            if !seen.insert(spec.endpoint.0.clone()) {
                continue;
            }
            let Some(endpoint) = catalog.endpoint(&spec.endpoint) else {
                continue;
            };
            if let Some(var) = credential_var(&endpoint.auth) {
                names.insert(var);
            }
        }
    }
    names.extend(crate::octet::custom::credential_variables());
    names.into_iter().collect()
}

fn credential_var(auth: &octet_ai::Auth) -> Option<String> {
    match auth {
        octet_ai::Auth::BearerEnv { var }
        | octet_ai::Auth::HeaderEnv { var, .. }
        | octet_ai::Auth::HeaderBearerEnv { var, .. } => Some(var.clone()),
        _ => None,
    }
}

fn auth_config(auth: &Auth) -> octet_ai::AuthConfig {
    match auth {
        Auth::BearerEnv { var } => octet_ai::AuthConfig::BearerEnv { var: var.clone() },
        Auth::HeaderEnv { name, var } => octet_ai::AuthConfig::HeaderEnv {
            name: name.to_string(),
            var: var.clone(),
        },
        Auth::HeaderBearerEnv { name, var } => octet_ai::AuthConfig::HeaderBearerEnv {
            name: name.to_string(),
            var: var.clone(),
        },
        _ => octet_ai::AuthConfig::None,
    }
}

/// Every model octet knows about, sorted by id.
pub fn choices() -> Result<Vec<Choice>, String> {
    catalog().map(|catalog| {
        let mut choices: Vec<Choice> = catalog
            .models()
            .map(|spec| Choice::from_spec(&catalog, spec))
            .collect();
        choices.sort_by(|left, right| left.id.cmp(&right.id));
        choices
    })
}

impl Choice {
    fn from_spec(catalog: &ModelCatalog, spec: &octet_ai::ModelSpec) -> Self {
        let provider = spec.endpoint.0.clone();
        let provider_label = catalog
            .endpoint_label(&EndpointId(provider.clone()))
            .map(str::to_string)
            .unwrap_or_else(|| provider.clone());
        let (available, needs) = credential(catalog, &provider);
        Self {
            id: spec.id.0.clone(),
            name: spec
                .display_name
                .clone()
                .unwrap_or_else(|| spec.api_name.clone()),
            provider,
            provider_label,
            context_window: spec.limits.context_window,
            available,
            needs,
        }
    }
}

fn credential(catalog: &ModelCatalog, provider: &str) -> (bool, Option<String>) {
    let Some(endpoint) = catalog.endpoint(&EndpointId(provider.to_string())) else {
        return (true, None);
    };
    match &endpoint.auth {
        Auth::BearerEnv { var } | Auth::HeaderEnv { var, .. } => {
            // The app's own key counts even before it reaches the environment,
            // so the picker does not call a signed-in provider unconfigured.
            if std::env::var_os(var).is_some() || super::credentials::has_stored(provider) {
                (true, None)
            } else {
                (false, Some(var.clone()))
            }
        }
        // Static and dynamically resolved credentials cannot be judged here.
        _ => (true, None),
    }
}

/// Resolves a model id into the endpoint binding the agent needs.
pub fn resolve(id: &str) -> Result<Model, String> {
    catalog()?
        .resolve(&ModelId(id.to_string()))
        .map_err(|error| format!("{id}: {error}"))
}

/// The model octet itself would use: `model` in `~/.octet/config.toml`.
pub fn default_model() -> Option<String> {
    let path = config_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    model_key(&text)
}

fn config_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".octet/config.toml"))
}

/// The `model = "…"` line of octet's config, if it has one.
fn model_key(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("model") else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('=') else {
            continue;
        };
        let value = rest.trim().trim_end_matches(',');
        let value = match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            Some(quoted) => quoted,
            None => value.strip_prefix('\'').and_then(|v| v.strip_suffix('\''))?,
        };
        if value.is_empty() {
            return None;
        }
        return Some(value.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_model_key_from_octets_config() {
        let text = "reasoning = \"high\"\nmodel = \"claude-sonnet-4-6\"\n";
        assert_eq!(model_key(text).as_deref(), Some("claude-sonnet-4-6"));
        assert_eq!(model_key("model='gpt-6'\n").as_deref(), Some("gpt-6"));
        // `models` is the cycling scope, not the default model.
        assert_eq!(model_key("models = \"openai/*\"\n"), None);
        assert_eq!(model_key("reasoning = \"high\"\n"), None);
    }

    #[test]
    fn the_bundled_catalog_has_models_and_resolves_one() {
        let choices = choices().expect("octet's catalog");
        assert!(!choices.is_empty());
        let first = &choices[0];
        let model = resolve(&first.id).expect("a resolvable model");
        assert_eq!(model.spec.id.0, first.id);
    }
}
