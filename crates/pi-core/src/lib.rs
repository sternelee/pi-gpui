//! Pi's backend, with no UI in it: the octet engine, the session store, the
//! extension installer and the settings file. The desktop app draws it with
//! gpui and the nsh app draws it with TSX; both call the same functions.

pub mod jsonl;
pub mod octet;
pub mod sessions;
pub mod attachments;
pub mod settings;

/// The tokio this crate links, so a front end can hold its channels without
/// resolving a second copy.
pub use tokio;
pub mod diff;
pub mod session_search;
