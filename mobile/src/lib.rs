//! A phone client for a desktop Pi GPUI session: list the sessions, open one,
//! read it, and send it a prompt.
//!
//! It runs no agent and holds no session. Everything on this screen came from
//! the desktop's relay over HTTP (`docs/MOBILE_RELAY.md`), and a prompt it
//! sends is handed to the desktop's octet, which is where the work happens.
//! That is the whole point: a phone has no shell, no project files and no
//! model, so it must not pretend to have them.

use nsh_core::element::desktop::window as app_window;
use nsh_core::element::{input, scroll};
use nsh_core::platform::HttpRequest;
use nsh_core::storage::Storage;
use nsh_core::prelude::*;
use nsh_base::theme;

/// What the app remembers between launches: where the desktop is, and the
/// token pairing gave it.
const STORE_URL: &str = "relay.url";
const STORE_TOKEN: &str = "relay.token";

/// One session as the relay lists it.
#[derive(Clone, PartialEq, Default)]
struct Session {
    id: String,
    title: String,
    entries: u64,
}

/// One message, reduced to what a phone shows: who said it and what.
#[derive(Clone, PartialEq, Debug)]
struct Message {
    /// The entry id, which is also the cursor for the next fetch.
    id: String,
    author: Author,
    text: String,
}

/// An approval the desktop is waiting on. Answering it here answers it there:
/// octet's confirmation is a one-shot, so whichever screen is first wins.
#[derive(Clone, PartialEq, Debug)]
struct Approval {
    id: String,
    prompt: String,
    detail: Option<String>,
    /// Reaches outside the project, so the card says so.
    warn: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Author {
    You,
    Agent,
}

/// The app's state: everything the screen reads.
#[derive(Clone, Default, PartialEq)]
struct State {
    /// The relay's base address, as the user typed it.
    url: String,
    token: String,
    sessions: Vec<Session>,
    /// The session being read, if any.
    open: Option<Session>,
    messages: Vec<Message>,
    /// Cards the desktop is waiting on, as of the last sync.
    approvals: Vec<Approval>,
    /// The composer's text.
    draft: String,
    /// What to show instead of content: a problem, or what we are waiting for.
    status: String,
}

/// The app's UI set (`nsh.json` `"rust"`).
#[native_module("mobile/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The application's root component.
#[component]
pub fn App() -> impl IntoElement {
    let state = signal(State {
        url: Storage::get_item(STORE_URL).unwrap_or_else(|| "http://127.0.0.1:7331".to_string()),
        token: Storage::get_item(STORE_TOKEN).unwrap_or_default(),
        ..State::default()
    });
    // The address and token are also what the requests need, so keep them
    // where a handler can read them without threading the signal through.
    let base = signal(state.get().url.clone());
    let token = signal(state.get().token.clone());

    let content = move || {
        let current = state.get();
        let body: AnyElement = if current.token.trim().is_empty() {
            pairing_form(state, base, token).into_element()
        } else if let Some(open) = current.open.clone() {
            conversation(state, open).into_element()
        } else {
            session_list(state, base, token).into_element()
        };
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(view().flex_1().p_safe_area().child(body))
    };
    app_window().id("main").content(content)
}

/// Where a paired app starts: the sessions the desktop has.
fn session_list(
    state: Signal<State>,
    base: Signal<String>,
    token: Signal<String>,
) -> impl IntoElement {
    let refresh = {
        let state = state;
        let base = base;
        let token = token;
        move || {
            let url = base.get();
            let token = token.get();
            let state = state;
            spawn(async move {
                let listed = fetch_sessions(&url, &token).await;
                state.update(|current| match listed {
                    Ok(sessions) => {
                        current.sessions = sessions;
                        current.status = String::new();
                    }
                    Err(error) => current.status = error,
                });
            })
            .detach_task();
        }
    };
    // Load once when the list first shows: a phone that reopens the app should
    // not stare at an empty list until it thinks to pull.
    refresh();

    let rows = state.get().sessions;
    let status = state.get().status;
    view()
        .flex_1()
        .flex_col()
        .gap_2()
        .p_4()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(text("Sessions").text_size(px(22.0)).flex_1())
                .child(local_button(state, "Forget", true)),
        )
        .when(!status.is_empty(), |this| {
            this.child(text(status).text_size(px(13.0)).text_color(move || theme().muted_foreground))
        })
        .when(rows.is_empty(), |this| {
            this.child(
                text("No sessions yet. Open one on the desktop.")
                    .text_size(px(14.0))
                    .text_color(move || theme().muted_foreground),
            )
        })
        .child(
            scroll().flex_1().child(
                view().flex_col().gap_1().children(rows.into_iter().map(move |session| {
                    let id = session.id.clone();
                    let state_for_open = state;
                    view()
                        .flex_col()
                        .gap_1()
                        .p_3()
                        .rounded(px(10.0))
                        .bg(move || theme().secondary)
                        .on_press(move || {
                            let state = state_for_open;
                            let id = id.clone();
                            open_session(state, id);
                        })
                        .child(
                            text(session.title.clone())
                                .text_size(px(15.0)),
                        )
                        .child(
                            text(format!("{} entries", session.entries))
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                        )
                })),
            ),
        )
}

/// Reads one session: its messages, and a composer to add to it.
fn conversation(state: Signal<State>, open: Session) -> impl IntoElement {
    let messages = state.get().messages;
    let approvals = state.get().approvals;
    let draft = state.get().draft.clone();
    let status = state.get().status;
    let back = {
        let state = state;
        move || {
            state.update(|current| {
                current.open = None;
                current.messages.clear();
                current.status.clear();
            })
        }
    };
    let send = {
        let state = state;
        let id = open.id.clone();
        move || {
            let text = state.get().draft.trim().to_string();
            if text.is_empty() {
                return;
            }
            let id = id.clone();
            let state = state;
            state.update(|current| {
                current.draft.clear();
                current.status = "Sending…".to_string();
            });
            spawn(async move {
                let current = state.get();
                let result = post_prompt(&current.url, &current.token, &id, &text).await;
                let approvals = fetch_approvals(&current.url, &current.token).await;
                // The answer arrives by reading the session again: the relay
                // streams it, and a poll after sending shows the prompt at
                // once, which is the feedback that matters.
                let messages = fetch_messages(&current.url, &current.token, &id).await;
                state.update(|state| {
                    state.status = result.unwrap_or_default();
                    if let Ok(messages) = messages {
                        state.messages = messages;
                    }
                    if let Ok(approvals) = approvals {
                        state.approvals = approvals;
                    }
                });
            })
            .detach_task();
        }
    };

    view()
        .flex_1()
        .flex_col()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .p_3()
                .child(
                    view()
                        .px_3()
                        .py_1()
                        .rounded(px(8.0))
                        .bg(move || theme().secondary)
                        .on_press(back)
                        .child(text("Back").text_size(px(14.0))),
                )
                .child(text(open.title.clone()).text_size(px(16.0)).flex_1()),
        )
        .when(!approvals.is_empty(), |this| {
            this.child(approval_strip(state, approvals))
        })
        .child(
            scroll().flex_1().p_3().child(
                view().flex_col().gap_2().children(messages.into_iter().map(|message| {
                    let agent = matches!(message.author, Author::Agent);
                    view()
                        .flex_col()
                        .gap_1()
                        .p_3()
                        .rounded(px(10.0))
                        .max_w(px(320.0))
                        .when(agent, |this| this.bg(move || theme().secondary))
                        .child(
                            text(if agent { "octet" } else { "you" })
                                .text_size(px(11.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(text(message.text).text_size(px(14.0)))
                })),
            ),
        )
        .when(!status.is_empty(), |this| {
            this.child(
                view().px_3().child(
                    text(status.clone())
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                ),
            )
        })
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .p_3()
                .child(
                    input()
                        .flex_1()
                        .value(draft)
                        .placeholder("Message octet…")
                        .on_change({
                            let state = state;
                            move |value: &str| {
                                let value = value.to_string();
                                state.update(|current| current.draft = value);
                            }
                        }),
                )
                .child(
                    view()
                        .px_4()
                        .py_2()
                        .rounded(px(10.0))
                        .bg(move || theme().primary)
                        .on_press(send)
                        .child(
                            text("Send")
                                .text_size(px(15.0))
                                .text_color(move || theme().primary_foreground),
                        ),
                ),
        )
}

/// The cards the desktop is waiting on, above the conversation.
///
/// A card that reaches outside the project asks twice: the first press opens
/// what it would do, the second allows it. A phone is the screen least likely
/// to be read carefully, so the one card that can change the machine should
/// not be one press away.
fn approval_strip(state: Signal<State>, approvals: Vec<Approval>) -> impl IntoElement {
    // Which dangerous cards the user has opened. Keyed by id so a card that
    // arrives later starts closed.
    let revealed = signal(Vec::<String>::new());
    view().flex_col().gap_2().p_3().children(approvals.into_iter().map(
        move |card| {
            let open = revealed.get().contains(&card.id);
            let needs_reveal = card.warn && !open;
            // One handler, two buttons: `Rc` so both can hold it.
            let answer: std::rc::Rc<dyn Fn(bool)> = {
                let state = state;
                let id = card.id.clone();
                std::rc::Rc::new(move |approved: bool| {
                    let state = state;
                    let id = id.clone();
                    spawn(async move {
                        let current = state.get();
                        match post_approval(&current.url, &current.token, &id, approved).await {
                            Ok(true) => {
                                let id = id.clone();
                                state.update(|state| {
                                    state.approvals.retain(|card| card.id != id);
                                    state.status.clear();
                                });
                            }
                            Ok(false) => state.update(|state| {
                                state.status =
                                    "The desktop already answered this.".to_string();
                            }),
                            Err(error) => state.update(|state| state.status = error),
                        }
                    })
                    .detach_task();
                })
            };
            let reveal = {
                let revealed = revealed;
                let id = card.id.clone();
                move || {
                    let id = id.clone();
                    revealed.update(|open| {
                        if !open.contains(&id) {
                            open.push(id);
                        }
                    });
                }
            };

            view()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(10.0))
                .bg(move || theme().secondary)
                .when(card.warn, |this| {
                    this.border_1()
                        .border_color(move || theme().destructive)
                })
                .child(
                    text(format!("Approval needed · {}", card.prompt))
                        .text_size(px(14.0)),
                )
                .when_some(card.detail.clone(), |this, detail| {
                    // Shown only once it matters: a closed card says what it
                    // asks and nothing else.
                    this.when(open || !card.warn, |this| {
                        this.child(
                            text(detail)
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                        )
                    })
                })
                .when(card.warn && !open, |this| {
                    this.child(
                        text("This changes the machine outside the project.")
                            .text_size(px(12.0))
                            .text_color(move || theme().destructive),
                    )
                })
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .justify_end()
                        .child(
                            view()
                                .px_3()
                                .py_1()
                                .rounded(px(8.0))
                                .bg(move || theme().background)
                                .on_press({
                                    let answer = std::rc::Rc::clone(&answer);
                                    move || answer(false)
                                })
                                .child(text("Deny").text_size(px(13.0))),
                        )
                        .child(
                            view()
                                .px_3()
                                .py_1()
                                .rounded(px(8.0))
                                .bg(move || theme().primary)
                                .on_press(move || {
                                    if needs_reveal {
                                        reveal();
                                    } else {
                                        answer(true);
                                    }
                                })
                                .child(
                                    text(if needs_reveal { "Review" } else { "Allow" })
                                        .text_size(px(13.0))
                                        .text_color(move || theme().primary_foreground),
                                ),
                        ),
                )
        },
    ))
}

/// The first screen: the relay's address, the pairing code, and the exchange.
fn pairing_form(
    state: Signal<State>,
    base: Signal<String>,
    token: Signal<String>,
) -> impl IntoElement {
    let url = state.get().url;
    let code = signal(String::new());
    let pair = {
        let state = state;
        let base = base;
        let token = token;
        move || {
            let url = base.get();
            let presented = code.get();
            let state = state;
            let token = token;
            state.update(|current| current.status = "Pairing…".to_string());
            spawn(async move {
                match exchange_code(&url, &presented).await {
                    Ok(pairing) => {
                        let _ = Storage::set_item(STORE_URL, &url);
                        let _ = Storage::set_item(STORE_TOKEN, &pairing);
                        token.set(pairing.clone());
                        state.update(|current| {
                            current.token = pairing;
                            current.status = String::new();
                        });
                    }
                    Err(error) => state.update(|current| current.status = error),
                }
            })
            .detach_task();
        }
    };
    let status = state.get().status;

    view()
        .flex_1()
        .flex_col()
        .gap_3()
        .p_4()
        .justify_center()
        .child(text("Pair with the desktop").text_size(px(20.0)))
        .child(
            text("Open the desktop app's relay, then type the code it shows.")
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            text("Address")
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(input().value(url).placeholder("http://192.168.1.10:7331").on_change(
            {
                let state = state;
                let base = base;
                move |value: &str| {
                    let value = value.to_string();
                    base.set(value.clone());
                    state.update(|current| current.url = value);
                }
            },
        ))
        .child(
            text("Pairing code")
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
        .child(
            input()
                .value(code.get())
                .placeholder("000000")
                .keyboard_type(KeyboardType::Number)
                .on_change(move |value: &str| code.set(value.to_string())),
        )
        .child(
            view()
                .flex_row()
                .justify_end()
                .child(
                    view()
                        .px_5()
                        .py_3()
                        .rounded(px(10.0))
                        .bg(move || theme().primary)
                        .on_press(pair)
                        .child(
                            text("Pair")
                                .text_size(px(16.0))
                                .text_color(move || theme().primary_foreground),
                        ),
                ),
        )
        .when(!status.is_empty(), |this| {
            this.child(
                text(status)
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground),
            )
        })
}

/// A small button for the list header. `reset` forgets the pairing.
fn local_button(state: Signal<State>, label: &str, reset: bool) -> impl IntoElement {
    let state_for_click = state;
    view()
        .px_3()
        .py_1()
        .rounded(px(8.0))
        .bg(move || theme().secondary)
        .on_press(move || {
            if reset {
                Storage::remove_item(STORE_TOKEN);
                Storage::remove_item(STORE_URL);
                state_for_click.update(|current| {
                    current.token.clear();
                    current.sessions.clear();
                    current.open = None;
                    current.messages.clear();
                    current.status.clear();
                });
            }
        })
        .child(text(label.to_string()).text_size(px(13.0)))
}

// --- the relay's HTTP surface -------------------------------------------------

/// The sessions the desktop has, newest first.
async fn fetch_sessions(url: &str, token: &str) -> Result<Vec<Session>, String> {
    let body = get(url, token, "/sessions").await?;
    let parsed: serde_json::Value =
        serde_json::from_str(&body).map_err(|_| "the relay answered with something else".to_string())?;
    let mut sessions = Vec::new();
    for entry in parsed
        .get("sessions")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
    {
        sessions.push(Session {
            id: text_of(entry, "id"),
            title: text_of(entry, "title"),
            entries: entry.get("entries").and_then(|value| value.as_u64()).unwrap_or(0),
        });
    }
    Ok(sessions)
}

/// One session's messages, in order.
async fn fetch_messages(url: &str, token: &str, id: &str) -> Result<Vec<Message>, String> {
    let body = get(url, token, &format!("/sessions/{id}/entries")).await?;
    let parsed: serde_json::Value = serde_json::from_str(&body)
        .map_err(|_| "the relay answered with something else".to_string())?;
    let mut messages = Vec::new();
    for entry in parsed
        .get("entries")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
    {
        let Some(message) = read_entry(entry) else {
            continue;
        };
        messages.push(message);
    }
    Ok(messages)
}

/// One entry of octet's journal, reduced to a message. Tool calls, reasoning
/// and the journal's bookkeeping records are not messages and stay out.
///
/// The shape is octet's: `{"id":…,"value":{"type":"message","User":{"content":
/// [{"Text":"…"}]}}}`.
fn read_entry(entry: &serde_json::Value) -> Option<Message> {
    let id = text_of(entry, "id");
    let value = entry.get("value")?;
    if value.get("type").and_then(|kind| kind.as_str()) != Some("message") {
        return None;
    }
    let (author, payload) = if let Some(payload) = value.get("User") {
        (Author::You, payload)
    } else if let Some(payload) = value.get("Assistant") {
        (Author::Agent, payload)
    } else {
        return None;
    };
    let mut text = String::new();
    for part in payload
        .get("content")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
    {
        // Only text parts are shown: reasoning is the agent's own, and a
        // tool call's output is not something the user wrote or was told.
        if let Some(body) = part.get("Text").and_then(|value| value.as_str()) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(body);
        }
    }
    if text.trim().is_empty() {
        return None;
    }
    Some(Message { id, author, text })
}

/// Hands a prompt to the desktop's octet.
async fn post_prompt(url: &str, token: &str, id: &str, text: &str) -> Result<String, String> {
    let body = serde_json::json!({ "id": id, "text": text }).to_string();
    let response = fetch(
        HttpRequest::post(format!("{}/prompt", trim_url(url)), body)
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json"),
    )
    .await
    .map_err(|error| format!("could not reach the desktop: {error}"))?;
    if response.status() == 202 {
        Ok(String::new())
    } else if response.status() == 409 {
        Err("The desktop does not have this session open.".to_string())
    } else {
        Err(format!("the relay answered {}", response.status()))
    }
}

/// The approval cards the desktop is waiting on.
async fn fetch_approvals(url: &str, token: &str) -> Result<Vec<Approval>, String> {
    let body = get(url, token, "/approvals").await?;
    let parsed: serde_json::Value = serde_json::from_str(&body)
        .map_err(|_| "the relay answered with something else".to_string())?;
    Ok(read_approvals(&parsed))
}

/// The cards in a `/approvals` response.
fn read_approvals(parsed: &serde_json::Value) -> Vec<Approval> {
    parsed
        .get("approvals")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .map(|card| Approval {
            id: text_of(card, "id"),
            prompt: text_of(card, "prompt"),
            detail: card
                .get("detail")
                .and_then(|value| value.as_str())
                .map(str::to_string),
            warn: card
                .get("warn")
                .and_then(|value| value.as_bool())
                .unwrap_or(false),
        })
        .collect()
}

/// Answers a card. `Ok(true)` when this call answered it, `Ok(false)` when the
/// desktop already had - which the screen should say, not hide.
async fn post_approval(
    url: &str,
    token: &str,
    id: &str,
    approved: bool,
) -> Result<bool, String> {
    let body = serde_json::json!({ "id": id, "approved": approved }).to_string();
    let response = fetch(
        HttpRequest::post(format!("{}/approval", trim_url(url)), body)
            .header("Authorization", format!("Bearer {token}"))
            .header("Content-Type", "application/json"),
    )
    .await
    .map_err(|error| format!("could not reach the desktop: {error}"))?;
    match response.status() {
        202 => Ok(true),
        409 => Ok(false),
        other => Err(format!("the relay answered {other}")),
    }
}

/// Trades a pairing code for a token.
async fn exchange_code(url: &str, code: &str) -> Result<String, String> {
    let response = fetch(format!(
        "{}/pair?code={}",
        trim_url(url),
        code.trim()
    ))
    .await
    .map_err(|error| format!("could not reach the desktop: {error}"))?;
    if !response.ok() {
        return Err("That code did not work. Check the desktop and try again.".to_string());
    }
    let body = String::from_utf8_lossy(&response.body).into_owned();
    let parsed: serde_json::Value =
        serde_json::from_str(&body).map_err(|_| "the relay answered with something else".to_string())?;
    parsed
        .get("token")
        .and_then(|value| value.as_str())
        .map(str::to_string)
        .ok_or_else(|| "the relay did not send a token".to_string())
}

/// A GET with the token, answered as text.
async fn get(url: &str, token: &str, path: &str) -> Result<String, String> {
    let response = fetch(
        HttpRequest::get(format!("{}{}", trim_url(url), path))
            .header("Authorization", format!("Bearer {token}")),
    )
    .await
    .map_err(|error| format!("could not reach the desktop: {error}"))?;
    if response.status() == 401 {
        return Err("The desktop does not recognise this phone. Pair again.".to_string());
    }
    if !response.ok() {
        return Err(format!("the relay answered {}", response.status()));
    }
    Ok(String::from_utf8_lossy(&response.body).into_owned())
}

/// Strips a trailing slash so paths concatenate cleanly.
fn trim_url(url: &str) -> &str {
    url.trim().trim_end_matches('/')
}

/// Keeps a spawned task running: `Spawned` cancels on drop, and every task
/// here is one the app wants to finish - a request, or the follow-up that
/// stores what it returned.
trait DetachTask {
    fn detach_task(self);
}

impl<T: 'static> DetachTask for Spawned<T> {
    fn detach_task(self) {
        std::mem::forget(self);
    }
}

fn text_of(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string()
}

/// Opens a session: clears what the last one showed and reads this one.
fn open_session(state: Signal<State>, id: String) {
    let session = state
        .get()
        .sessions
        .iter()
        .find(|session| session.id == id)
        .cloned()
        .unwrap_or_default();
    state.update(|current| {
        current.open = Some(session);
        current.messages.clear();
        current.status = String::new();
    });
    spawn(async move {
        let current = state.get();
        let messages = fetch_messages(&current.url, &current.token, &id).await;
        let approvals = fetch_approvals(&current.url, &current.token).await;
        state.update(|state| {
            match messages {
                Ok(messages) => state.messages = messages,
                Err(error) => state.status = error,
            }
            if let Ok(approvals) = approvals {
                state.approvals = approvals;
            }
        });
    })
    .detach_task();
}

#[cfg(test)]
mod tests {
    use super::{read_entry, trim_url, Author};

    fn entry(value: serde_json::Value) -> serde_json::Value {
        serde_json::json!({ "type": "entry", "id": "001", "parent": null, "value": value })
    }

    #[test]
    fn a_user_message_is_read() {
        let message = read_entry(&entry(serde_json::json!({
            "type": "message",
            "User": { "content": [{ "Text": "hello" }] }
        })))
        .expect("a message");
        assert_eq!(message.id, "001");
        assert_eq!(message.author, Author::You);
        assert_eq!(message.text, "hello");
    }

    #[test]
    fn an_assistant_message_is_read() {
        let message = read_entry(&entry(serde_json::json!({
            "type": "message",
            "Assistant": { "content": [{ "Text": "hi" }] }
        })))
        .expect("a message");
        assert_eq!(message.author, Author::Agent);
        assert_eq!(message.text, "hi");
    }

    #[test]
    fn reasoning_and_tool_calls_are_not_messages() {
        // An assistant turn that only thought and called a tool shows nothing:
        // the phone shows what was said, not how it was produced.
        assert!(read_entry(&entry(serde_json::json!({
            "type": "message",
            "Assistant": { "content": [{ "Reasoning": "let me think" }] }
        })))
        .is_none());
        assert!(read_entry(&entry(serde_json::json!({
            "type": "message",
            "Assistant": { "content": [{ "ToolCall": { "id": "t", "name": "write", "args": {} } }] }
        })))
        .is_none());
    }

    #[test]
    fn several_text_parts_join_with_a_newline() {
        let message = read_entry(&entry(serde_json::json!({
            "type": "message",
            "User": { "content": [{ "Text": "one" }, { "Text": "two" }] }
        })))
        .expect("a message");
        assert_eq!(message.text, "one\ntwo");
    }

    #[test]
    fn bookkeeping_records_are_skipped() {
        // The journal also holds model changes and compactions; they are not
        // messages and must not appear as blank rows.
        assert!(read_entry(&entry(serde_json::json!({
            "type": "model", "model": "x"
        })))
        .is_none());
    }

    #[test]
    fn an_approval_carries_the_words_and_the_warning() {
        let cards = super::read_approvals(&serde_json::json!({
            "approvals": [
                {
                    "id": "tool-1",
                    "prompt": "Write this file?",
                    "detail": "File: \"a.txt\"",
                    "warn": false
                },
                {
                    "id": "tool-2",
                    "prompt": "Run this command?",
                    "detail": null,
                    "warn": true
                }
            ]
        }));
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].prompt, "Write this file?");
        assert!(!cards[0].warn);
        assert!(cards[1].warn, "a card outside the project must warn");
        assert_eq!(cards[1].detail, None);
    }

    #[test]
    fn no_cards_is_an_empty_list_not_an_error() {
        assert!(super::read_approvals(&serde_json::json!({"approvals": []})).is_empty());
        // A response without the key is still no cards, not a crash.
        assert!(super::read_approvals(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn a_trailing_slash_does_not_double_up() {
        assert_eq!(trim_url("http://host:1/"), "http://host:1");
        assert_eq!(trim_url(" http://host:1 "), "http://host:1");
        assert_eq!(trim_url("http://host:1"), "http://host:1");
    }
}
