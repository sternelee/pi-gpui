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
    pub context_window: u64,
    /// False when the provider's credential is visibly missing.
    pub available: bool,
    /// The environment variable that would make it available.
    pub needs: Option<String>,
}

/// octet's bundled catalog.
pub fn catalog() -> Result<ModelCatalog, String> {
    ModelCatalog::builtin().map_err(|error| format!("octet's model catalog: {error}"))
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
        let (available, needs) = credential(catalog, &provider);
        Self {
            id: spec.id.0.clone(),
            name: spec
                .display_name
                .clone()
                .unwrap_or_else(|| spec.api_name.clone()),
            provider,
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
            None => match value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
                Some(quoted) => quoted,
                None => return None,
            },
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
