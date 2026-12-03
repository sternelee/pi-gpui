//! Attachment text, shared by both front ends.

/// Text for display: paths of attachments this app (or pi's terminal UI)
/// created in the temp folder become `[Image]` or `[file name]`, as they
/// looked in the message field. The message itself keeps the real paths.
pub fn display_text(text: &str) -> String {
    let temp = std::env::temp_dir();
    let temp = temp.to_string_lossy();
    let temp = temp.trim_end_matches('/');
    if !text.contains(temp) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(position) = rest.find(temp) {
        out.push_str(&rest[..position]);
        let after = &rest[position + temp.len()..];
        let after = after.strip_prefix('/').unwrap_or(after);
        let replaced = if after.starts_with("pi-clipboard-") {
            let end = after.find(char::is_whitespace).unwrap_or(after.len());
            Some(("[Image]".to_string(), end))
        } else if let Some(tail) = after.strip_prefix("pi-gpui-attachments/") {
            tail.split_once('/').and_then(|(id, name_and_rest)| {
                let directory = std::env::temp_dir().join("pi-gpui-attachments").join(id);
                let name = std::fs::read_dir(directory)
                    .ok()?
                    .flatten()
                    .next()?
                    .file_name()
                    .to_string_lossy()
                    .into_owned();
                name_and_rest.starts_with(&name).then(|| {
                    let consumed = "pi-gpui-attachments/".len() + id.len() + 1 + name.len();
                    (format!("[{name}]"), consumed)
                })
            })
        } else {
            None
        };
        match replaced {
            Some((label, consumed)) => {
                out.push_str(&label);
                rest = &after[consumed..];
            }
            None => {
                out.push_str(&rest[position..position + temp.len()]);
                rest = &rest[position + temp.len()..];
            }
        }
    }
    out.push_str(rest);
    out
}
