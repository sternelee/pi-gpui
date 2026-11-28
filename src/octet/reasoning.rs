//! Reasoning levels, read from the model's own capabilities.
//!
//! octet declares which selectors a model accepts
//! (`ReasoningCapability::options`), and `Agent::set_reasoning` validates the
//! same list, so the picker offers exactly what the agent will take. A model
//! without a reasoning capability gets no levels at all, and the agent stays on
//! `ReasoningConfig::Off` until one is chosen.

use octet_ai::{Model, ReasoningCapability, ReasoningConfig};

/// One row of the thinking picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Level {
    /// What the picker shows: "High", "Default".
    pub label: String,
    /// The selector octet knows it by: "high", "default".
    pub value: String,
}

/// The levels a model accepts, in octet's order. Empty when it has no
/// reasoning control.
pub fn levels(model: &Model) -> Vec<Level> {
    let Some(capability) = &model.spec.capabilities.reasoning else {
        return Vec::new();
    };
    capability
        .options
        .as_ref()
        .map(|options| {
            options
                .values
                .iter()
                .map(|value| Level {
                    label: label(value),
                    value: value.clone(),
                })
                .collect()
        })
        .unwrap_or_else(|| default_range(capability))
}

/// The levels a model accepts when its catalog entry names no list: octet's
/// documented range, from the model's floor to its ceiling.
fn default_range(capability: &ReasoningCapability) -> Vec<Level> {
    const ALL: [&str; 6] = ["minimal", "low", "medium", "high", "xhigh", "max"];
    let floor = rank(capability.min_effort);
    let ceiling = rank(capability.max_effort);
    ALL.iter()
        .enumerate()
        .filter(|(index, _)| *index >= floor && *index <= ceiling)
        .map(|(_, value)| Level {
            label: label(value),
            value: value.to_string(),
        })
        .collect()
}

fn rank(effort: octet_ai::ReasoningEffort) -> usize {
    use octet_ai::ReasoningEffort;
    match effort {
        ReasoningEffort::Minimal => 0,
        ReasoningEffort::Low => 1,
        ReasoningEffort::Medium => 2,
        ReasoningEffort::High => 3,
        ReasoningEffort::Xhigh => 4,
        ReasoningEffort::Max | ReasoningEffort::Ultra => 5,
    }
}

/// A selector's display name.
fn label(value: &str) -> String {
    match value {
        "none" => "Off".to_string(),
        "default" => "Default".to_string(),
        "xhigh" => "Extra high".to_string(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

/// Turns a picked level into the config `Agent::set_reasoning` takes. An
/// unknown selector is not invented: it becomes `Off`.
pub fn config(value: &str) -> ReasoningConfig {
    ReasoningConfig::from_provider_value(value).unwrap_or(ReasoningConfig::Off)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str) -> Model {
        crate::octet::models::resolve(id).expect("a catalog model")
    }

    #[test]
    fn a_model_without_reasoning_offers_no_levels() {
        // The bundled catalog has models with and without the capability.
        let plain = model("gpt-4o-mini");
        assert!(levels(&plain).is_empty());
    }

    #[test]
    fn the_picker_offers_exactly_what_the_model_lists() {
        let model = model("claude-fable-5");
        let levels = levels(&model);
        assert!(!levels.is_empty());
        let values: Vec<&str> = levels.iter().map(|level| level.value.as_str()).collect();
        assert!(values.contains(&"high"));
        // The labels are for people; the values are octet's selectors.
        let high = levels
            .iter()
            .find(|level| level.value == "high")
            .expect("a high level");
        assert_eq!(high.label, "High");
        assert_eq!(config("high"), ReasoningConfig::Effort(octet_ai::ReasoningEffort::High));
    }

    #[test]
    fn an_unknown_selector_is_off_rather_than_invented() {
        assert_eq!(config("turbo"), ReasoningConfig::Off);
        assert_eq!(config("none"), ReasoningConfig::Off);
    }
}
