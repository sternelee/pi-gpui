//! Forms plugins ask inside tool calls (`prompt.form`): a few questions with
//! options to pick, free text, or both. The app draws the form and keeps the
//! answers while the user moves between questions; the plugin gets all of
//! them in one `prompt.result`.

//! Forms plugins ask inside tool calls (`prompt.form`): a few questions with
//! options to pick, free text, or both. The app draws the form and keeps the
//! answers while the user moves between questions; the plugin gets all of
//! them in one `prompt.result`.

use serde_json::{Value, json};

pub const MAX_QUESTIONS: usize = 20;
pub const MAX_OPTIONS: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct PromptForm {
    pub questions: Vec<FormQuestion>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FormQuestion {
    /// Echoed in the answer; the question's position when the plugin gave none.
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    /// Empty for a question answered with text only.
    pub options: Vec<FormOption>,
    /// Several options can be picked.
    pub multiple: bool,
    /// The user can type an answer of their own. Always true without options.
    pub allow_text: bool,
    /// The form does not move on until this question has an answer.
    pub required: bool,
    pub placeholder: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FormOption {
    pub label: String,
    pub description: Option<String>,
}

/// What the user gave for one question.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormAnswer {
    /// Picked options, ascending.
    pub selected: Vec<usize>,
    pub text: String,
}

impl FormQuestion {
    pub fn answered(&self, answer: &FormAnswer) -> bool {
        !answer.selected.is_empty() || (self.allow_text && !answer.text.trim().is_empty())
    }
}

impl PromptForm {
    pub fn parse(params: &Value) -> Result<Self, String> {
        let list = params["questions"]
            .as_array()
            .filter(|list| !list.is_empty())
            .ok_or("prompt.form needs a non-empty questions array")?;
        if list.len() > MAX_QUESTIONS {
            return Err(format!(
                "prompt.form takes at most {MAX_QUESTIONS} questions"
            ));
        }
        let mut questions = Vec::with_capacity(list.len());
        for (index, question) in list.iter().enumerate() {
            let title = text(&question["title"])
                .ok_or_else(|| format!("question {} needs a title", index + 1))?;
            let options: Vec<FormOption> = question["options"]
                .as_array()
                .map(|options| options.iter().filter_map(parse_option).collect())
                .unwrap_or_default();
            if options.len() > MAX_OPTIONS {
                return Err(format!(
                    "question {} has more than {MAX_OPTIONS} options",
                    index + 1
                ));
            }
            let allow_text = options.is_empty() || question["allowText"].as_bool().unwrap_or(false);
            questions.push(FormQuestion {
                id: text(&question["id"]).unwrap_or_else(|| index.to_string()),
                title,
                description: text(&question["description"]),
                multiple: !options.is_empty() && question["multiple"].as_bool().unwrap_or(false),
                allow_text,
                required: question["required"].as_bool().unwrap_or(true),
                placeholder: text(&question["placeholder"]).unwrap_or_else(|| {
                    if options.is_empty() {
                        "Type your answer".to_string()
                    } else {
                        "Other".to_string()
                    }
                }),
                options,
            });
        }
        Ok(Self { questions })
    }

    /// The `answers` array of `prompt.result`: one entry per question, in
    /// order. A question without an answer has an empty `selected` and no
    /// `text`.
    pub fn result(&self, answers: &[FormAnswer]) -> Value {
        let empty = FormAnswer::default();
        Value::Array(
            self.questions
                .iter()
                .enumerate()
                .map(|(index, question)| {
                    let answer = answers.get(index).unwrap_or(&empty);
                    let selected: Vec<usize> = answer
                        .selected
                        .iter()
                        .copied()
                        .filter(|option| *option < question.options.len())
                        .collect();
                    let labels: Vec<&str> = selected
                        .iter()
                        .map(|option| question.options[*option].label.as_str())
                        .collect();
                    let mut entry = json!({
                        "id": question.id.as_str(),
                        "selected": selected,
                        "labels": labels,
                    });
                    let typed = answer.text.trim();
                    if question.allow_text && !typed.is_empty() {
                        entry["text"] = json!(typed);
                    }
                    entry
                })
                .collect(),
        )
    }
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| String::from(text.to_string()))
}

/// An option is a string or `{ label, description? }`.
fn parse_option(value: &Value) -> Option<FormOption> {
    if let Some(label) = text(value) {
        return Some(FormOption {
            label,
            description: None,
        });
    }
    Some(FormOption {
        label: text(&value["label"])?,
        description: text(&value["description"]),
    })
}

