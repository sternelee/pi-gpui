//! Provider sign-in without octet's CLI.
//!
//! octet's agents read a provider's key from the environment (`OPENAI_API_KEY`,
//! `ANTHROPIC_API_KEY` in the bundled catalog; `octet`'s own config may add
//! more). The app therefore owns the key: it is kept in a file only the user
//! can read, in the app's data folder, and put into the process environment
//! before any agent is built. Nothing here reads or writes octet's private
//! credential store — a subscription signed in through `octet --login` keeps
//! working because octet's own resolvers still run first.
//!
//! The environment is process-wide and `std::env::set_var` is unsafe for that
//! reason, which is why every write goes through [`apply`] and only at startup
//! or after a deliberate sign-in. A session started before the key was set has
//! to be reloaded (⌘⇧R): its agent's endpoint was built with the old
//! environment.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use octet_ai::{Auth, EndpointId};

/// Where the keys live: `credentials.json` in the app's data folder.
fn path() -> Option<PathBuf> {
    crate::sessions::app_data_directory().map(|directory| directory.join("credentials.json"))
}

/// The variables the app knows how to fill, in the order the sign-in page
/// offers them: `(provider, variable, label)`.
pub fn known() -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    if let Ok(catalog) = crate::octet::models::catalog() {
        let mut seen = std::collections::BTreeSet::new();
        for spec in catalog.models() {
            let provider = spec.endpoint.0.clone();
            let Some(endpoint) = catalog.endpoint(&EndpointId(provider.clone())) else {
                continue;
            };
            // Only a variable the catalog itself names can be filled here;
            // a statically configured or dynamically resolved endpoint is
            // octet's business.
            let (var, label) = match &endpoint.auth {
                Auth::BearerEnv { var } | Auth::HeaderEnv { var, .. } => (
                    var.clone(),
                    // A declared provider's own name beats the id it is
                    // registered under.
                    catalog
                        .endpoint_label(&EndpointId(provider.clone()))
                        .map(str::to_string)
                        .unwrap_or_else(|| provider_label(&provider)),
                ),
                _ => continue,
            };
            if seen.insert(provider.clone()) {
                entries.push(Entry {
                    provider,
                    variable: var,
                    label,
                });
            }
        }
    }
    entries
}

/// The provider's display name. The ids in octet's catalog are lowercase, and
/// two of them have an acronym that capitalizing the first letter would ruin
/// ("Openai"), so the names are spelled here.
fn provider_label(provider: &str) -> String {
    match provider {
        "openai" => "OpenAI".to_string(),
        "anthropic" => "Anthropic".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

/// One provider the app can sign in to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The endpoint id in octet's catalog (`openai`).
    pub provider: String,
    /// The environment variable octet reads it from (`OPENAI_API_KEY`).
    pub variable: String,
    /// What the sign-in page calls it ("OpenAI").
    pub label: String,
}

/// Keys the user stored, keyed by provider. The value is the key; the file
/// holds nothing else, so a lost file loses only the keys.
fn read_file() -> BTreeMap<String, String> {
    let Some(path) = path() else {
        return BTreeMap::new();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn write_file(keys: &BTreeMap<String, String>) -> Result<(), String> {
    let Some(path) = path() else {
        return Err("no app data folder".to_string());
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(keys).map_err(|error| error.to_string())?;
    std::fs::write(&path, text).map_err(|error| format!("{}: {error}", path.display()))?;
    // Only the user may read it: the key is a bearer credential.
    restrict(&path)?;
    Ok(())
}

#[cfg(unix)]
fn restrict(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(not(unix))]
fn restrict(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// Whether a provider has a key the app can use: already in the environment
/// (a terminal launch or `octet --login` may have set it), or stored by the
/// app. [`apply`] puts a stored key into the environment, so a stored-only
/// provider counts once the app has started.
pub fn signed_in(entry: &Entry) -> bool {
    std::env::var_os(&entry.variable).is_some() || has_stored(&entry.provider)
}

/// Whether the app itself holds a key for `provider`.
pub fn has_stored(provider: &str) -> bool {
    read_file().contains_key(provider)
}

/// Stores a key and puts it into the environment, so an agent started after
/// this sees it. An empty key signs out.
pub fn store(entry: &Entry, key: &str) -> Result<(), String> {
    let key = key.trim();
    let mut keys = read_file();
    if key.is_empty() {
        keys.remove(&entry.provider);
    } else {
        keys.insert(entry.provider.clone(), key.to_string());
    }
    write_file(&keys)?;
    apply();
    Ok(())
}

/// Signs out of one provider: forget the stored key and clear the variable.
pub fn sign_out(entry: &Entry) -> Result<(), String> {
    let mut keys = read_file();
    keys.remove(&entry.provider);
    write_file(&keys)?;
    // The process may have been started with the variable set; clearing it is
    // what makes the picker show the provider as needing a key again.
    unsafe { std::env::remove_var(&entry.variable) };
    apply();
    Ok(())
}

/// Puts every stored key into the environment. Called once at startup, before
/// any agent exists, and after a sign-in.
pub fn apply() {
    for (provider, key) in read_file() {
        let Some(entry) = known().into_iter().find(|entry| entry.provider == provider) else {
            continue;
        };
        // A variable that is already set wins: it may come from the user's own
        // shell or from octet's subscription login, and overwriting it would
        // make the stored key silently take over.
        if std::env::var_os(&entry.variable).is_none() {
            unsafe { std::env::set_var(&entry.variable, key) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_catalog_names_a_variable_per_provider() {
        let entries = known();
        let openai = entries
            .iter()
            .find(|entry| entry.provider == "openai")
            .expect("openai in octet's catalog");
        assert_eq!(openai.variable, "OPENAI_API_KEY");
        assert_eq!(openai.label, "OpenAI");
        let anthropic = entries
            .iter()
            .find(|entry| entry.provider == "anthropic")
            .expect("anthropic in octet's catalog");
        assert_eq!(anthropic.variable, "ANTHROPIC_API_KEY");
        assert_eq!(anthropic.label, "Anthropic");
    }

    #[test]
    fn a_label_keeps_the_acronyms_and_capitalizes_the_rest() {
        assert_eq!(provider_label("openai"), "OpenAI");
        assert_eq!(provider_label("anthropic"), "Anthropic");
        assert_eq!(provider_label("openrouter"), "Openrouter");
        assert_eq!(provider_label(""), "");
    }
}
