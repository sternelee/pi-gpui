//! Shortcuts are written the macOS way in the code (`cmd-n`, `⌘N`). On Linux
//! the command key is Ctrl, so bindings and labels are translated here.

/// Shortcuts that would collide with a Linux habit get their own keys there:
/// (macOS binding, Linux binding, macOS label, Linux label).
const LINUX_OVERRIDES: &[(&str, &str, &str, &str)] = &[
    // Ctrl+Shift+C copies in every Linux terminal; it must not compact the session.
    ("cmd-shift-c", "ctrl-alt-c", "⌘⇧C", "Ctrl+Alt+C"),
];

/// A [`gpui::KeyBinding`] for a shortcut written the macOS way.
///
/// The keystroke is built at runtime (see [`binding`]), so it goes through
/// `load`, which parses it with the host's OS.
pub fn key_binding<A: gpui::Action>(
    keys: &str,
    action: A,
    context: Option<&str>,
    cx: &gpui::App,
) -> gpui::KeyBinding {
    let source = binding(keys);
    let predicate = context.map(|context| {
        std::rc::Rc::new(
            gpui::KeyBindingContextPredicate::parse(context)
                .unwrap_or_else(|error| panic!("invalid key context {context:?}: {error}")),
        )
    });
    gpui::KeyBinding::load(&source, Box::new(action), predicate, false, None, cx)
        .unwrap_or_else(|error| panic!("invalid keybinding {source:?}: {error:?}"))
}

/// A key binding: `cmd-shift-t` on macOS, `ctrl-shift-t` elsewhere.
pub fn binding(keys: &str) -> String {
    if cfg!(target_os = "macos") {
        keys.to_string()
    } else {
        linux_binding(keys)
    }
}

/// A shortcut label: `⌘⇧T` on macOS, `Ctrl+Shift+T` elsewhere.
pub fn label(keys: &str) -> String {
    if cfg!(target_os = "macos") {
        keys.to_string()
    } else {
        linux_label(keys)
    }
}

fn linux_binding(keys: &str) -> String {
    if let Some(found) = LINUX_OVERRIDES.iter().find(|entry| entry.0 == keys) {
        return found.1.to_string();
    }
    // A plugin may ask for `ctrl-cmd-x`; both are Ctrl here.
    keys.replace("cmd-", "ctrl-").replace("ctrl-ctrl-", "ctrl-")
}

fn linux_label(keys: &str) -> String {
    if let Some(found) = LINUX_OVERRIDES.iter().find(|entry| entry.2 == keys) {
        return found.3.to_string();
    }
    keys.split(' ')
        .map(|keystroke| {
            let (mut ctrl, mut alt, mut shift) = (false, false, false);
            let mut key = String::new();
            for character in keystroke.chars() {
                match character {
                    '⌘' | '⌃' => ctrl = true,
                    '⌥' => alt = true,
                    '⇧' => shift = true,
                    '↩' => key.push_str("Enter"),
                    other => key.push(other),
                }
            }
            let mut parts = Vec::new();
            if ctrl {
                parts.push("Ctrl");
            }
            if alt {
                parts.push("Alt");
            }
            if shift {
                parts.push("Shift");
            }
            if !key.is_empty() {
                parts.push(&key);
            }
            parts.join("+")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::{linux_binding, linux_label};

    #[test]
    fn linux_bindings() {
        assert_eq!(linux_binding("cmd-n"), "ctrl-n");
        assert_eq!(linux_binding("cmd-shift-t"), "ctrl-shift-t");
        assert_eq!(linux_binding("ctrl-cmd-x"), "ctrl-x");
        assert_eq!(linux_binding("escape"), "escape");
        // Not the terminal's copy shortcut.
        assert_eq!(linux_binding("cmd-shift-c"), "ctrl-alt-c");
    }

    #[test]
    fn linux_labels() {
        assert_eq!(linux_label("⌘N"), "Ctrl+N");
        assert_eq!(linux_label("⌘⇧T"), "Ctrl+Shift+T");
        assert_eq!(linux_label("⌥Enter"), "Alt+Enter");
        assert_eq!(linux_label("⌘↩"), "Ctrl+Enter");
        assert_eq!(linux_label("⌘1"), "Ctrl+1");
        assert_eq!(linux_label("⌘,"), "Ctrl+,");
        assert_eq!(linux_label("⌘⇧C"), "Ctrl+Alt+C");
    }
}
