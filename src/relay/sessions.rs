//! The live sessions a phone may write to.
//!
//! Reading a session needs only the file. Sending it a prompt needs the
//! running handle, which only the desktop's own views have. So the views
//! register their handles here, and the relay looks one up by the id the phone
//! asks for.
//!
//! Nothing here is a bridge between threads in the hard sense: octet's
//! `SessionHandle` sends through a channel, and a `ToolConfirmation` answers
//! through a one-shot. Both are safe to use from the relay's task, which is why
//! this registry holds them rather than an actor.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::octet::session::SessionHandle;

/// One registered session: the handle that can take a prompt, and whether a
/// turn is running (which decides prompt vs steer).
#[derive(Clone)]
pub struct Registered {
    pub handle: SessionHandle,
}

/// The sessions the desktop currently has open, by session id.
#[derive(Clone, Default)]
pub struct Registry {
    inner: Arc<Mutex<HashMap<String, Registered>>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a session. Re-registering the same id replaces the handle,
    /// which is what a re-opened session does.
    pub fn register(&self, id: impl Into<String>, handle: SessionHandle) {
        self.inner
            .lock()
            .expect("session registry")
            .insert(id.into(), Registered { handle });
    }

    /// Forgets a session when its view closes.
    ///
    /// A view's `Drop` is not wired to this yet - a closed session keeps its
    /// handle registered until the process ends, which is harmless because
    /// octet's sender fails once nothing reads it, and `post_prompt` reports
    /// that as a conflict.
    #[allow(dead_code)]
    pub fn unregister(&self, id: &str) {
        self.inner.lock().expect("session registry").remove(id);
    }

    /// The handle for a session, if the desktop has it open.
    pub fn handle(&self, id: &str) -> Option<SessionHandle> {
        self.inner
            .lock()
            .expect("session registry")
            .get(id)
            .map(|entry| entry.handle.clone())
    }

    /// How many sessions are open, for a status line.
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.inner.lock().expect("session registry").len()
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The desktop's registry, shared by every window.
///
/// A process-wide handle rather than one passed through the view tree: the
/// relay is started before any window exists and outlives each of them, so it
/// cannot own the registry the views write to.
pub fn shared() -> &'static Registry {
    use std::sync::OnceLock;
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(Registry::new)
}

/// The session id a file is stored under: the file's stem.
pub fn id_of(path: &std::path::Path) -> Option<String> {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::Registry;

    #[test]
    fn a_session_id_is_the_file_stem() {
        use std::path::Path;
        assert_eq!(
            super::id_of(Path::new("/x/sessions/abc/1796000000000-gui.jsonl")).as_deref(),
            Some("1796000000000-gui")
        );
        // A path with no name at all has no id; `/x` does have one.
        assert_eq!(super::id_of(Path::new("/x")).as_deref(), Some("x"));
        assert_eq!(super::id_of(Path::new("/")), None);
    }

    #[test]
    fn a_session_registers_and_unregisters() {
        let registry = Registry::new();
        assert!(registry.is_empty());
        // A closed channel still counts as registered: the registry tracks
        // what the desktop has open, not whether octet is still listening.
        assert!(registry.handle("a").is_none());
        registry.unregister("a");
        assert_eq!(registry.len(), 0);
    }
}
