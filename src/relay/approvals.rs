//! Approval cards a phone can see, and answer.
//!
//! octet asks through a one-shot: `ToolConfirmation::respond` takes the sender
//! out of its slot, so the second answer to the same card is silently dropped.
//! That property is what makes showing the card in two places safe - whichever
//! screen answers first wins, and the other learns nothing and breaks nothing.
//!
//! So this is a registry, not a coordinator. It holds the live cards by id, the
//! desktop answers them through its own row as it always did, and the phone
//! answers through here. No one has to lock anything or ask permission of the
//! other.
//!
//! Two limits are deliberate, and they are the reason a phone is not simply a
//! remote control:
//!
//! - **A card expires.** octet waits five minutes; a card that outlives its
//!   question would let a phone answer yesterday's prompt.
//! - **The phone sees the same words the desktop does** - the prompt, the
//!   scope line, and nothing else. No technical detail: that is for a screen
//!   the user is sitting in front of, reading the full argument projection.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::octet::ApprovalRequest;

/// How long a card stays answerable here. octet's own approval timeout is five
/// minutes; a card older than that has already been refused by the engine.
const CARD_TTL: Duration = Duration::from_secs(5 * 60);

/// The live approval cards, by their tool-call id.
#[derive(Clone, Default)]
pub struct Pending {
    inner: Arc<Mutex<HashMap<String, Card>>>,
}

struct Card {
    request: ApprovalRequest,
    expires: Instant,
}

/// What a phone is shown about a card: enough to decide, and no more.
#[derive(Debug, Clone, PartialEq)]
pub struct CardView {
    pub id: String,
    /// The short question octet asked ("Write this file?").
    pub prompt: String,
    /// The scope line ("File: \"a.txt\"").
    pub detail: Option<String>,
    /// Whether an answer here would reach outside the project.
    pub warn: bool,
}

impl Pending {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a card the desktop is showing. Called from the UI's event
    /// loop, once per card.
    pub fn add(&self, request: ApprovalRequest) {
        let id = request.id.clone();
        let mut cards = self.inner.lock().expect("approval registry");
        cards.retain(|_, card| card.expires > Instant::now());
        cards.insert(
            id,
            Card {
                request,
                expires: Instant::now() + CARD_TTL,
            },
        );
    }

    /// Forgets a card the desktop already answered, so a phone cannot answer
    /// it after the fact.
    pub fn remove(&self, id: &str) {
        self.inner.lock().expect("approval registry").remove(id);
    }

    /// The cards a phone may answer right now, oldest first.
    pub fn list(&self) -> Vec<CardView> {
        let now = Instant::now();
        let mut cards = self.inner.lock().expect("approval registry");
        cards.retain(|_, card| card.expires > now);
        let mut views: Vec<CardView> = cards
            .iter()
            .map(|(id, card)| CardView {
                id: id.clone(),
                prompt: card.request.confirmation.prompt.clone(),
                detail: card.request.confirmation.detail.clone(),
                warn: !card.request.kind().bulk_allowed(),
            })
            .collect();
        views.sort_by(|left, right| left.id.cmp(&right.id));
        views
    }

    /// Answers a card. `Ok(true)` when this call was the one that answered it;
    /// `Ok(false)` when the card was already answered or expired.
    ///
    /// The two are different answers to the phone: "you decided" versus
    /// "someone else did, or it is too late", and it should be able to say so.
    pub fn answer(&self, id: &str, approved: bool) -> Result<bool, String> {
        let card = {
            let mut cards = self.inner.lock().expect("approval registry");
            let Some(card) = cards.remove(id) else {
                return Ok(false);
            };
            card
        };
        if card.expires <= Instant::now() {
            return Ok(false);
        }
        // `respond` is idempotent in octet, but this card is already out of the
        // map: a second answer cannot reach it either way.
        card.request.respond(approved);
        Ok(true)
    }

    /// How many cards are live, for a status line.
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.list().len()
    }
}

/// The desktop's cards, shared by every window and the relay.
pub fn shared() -> &'static Pending {
    use std::sync::OnceLock;
    static PENDING: OnceLock<Pending> = OnceLock::new();
    PENDING.get_or_init(Pending::new)
}

#[cfg(test)]
mod tests {
    use super::Pending;

    #[test]
    fn an_unknown_card_is_not_answered() {
        // A phone asking about a card that has gone (answered on the desktop,
        // or expired) must be told nothing happened, not that it succeeded.
        let pending = Pending::new();
        assert_eq!(pending.answer("nope", true), Ok(false));
        assert!(pending.list().is_empty());
    }

    #[test]
    fn a_card_that_was_never_added_never_lists() {
        let pending = Pending::new();
        assert_eq!(pending.len(), 0);
        assert!(pending.list().is_empty());
    }

    #[test]
    fn removing_a_card_makes_it_unanswerable() {
        // This is what the desktop does when its own row is answered: the
        // phone must not get a second say afterwards.
        let pending = Pending::new();
        pending.remove("whatever");
        assert_eq!(pending.answer("whatever", true), Ok(false));
    }
}
