//! Git's changes, parsed: what the Changes panel draws. No UI here, so both
//! front ends read the same diff.

use std::ops::Range;
use std::path::PathBuf;

use crate::highlight::{Rgb, SyntaxColors};

/// Lines drawn per file; the rest is summarized. Keeps a huge generated
/// file from building thousands of elements.
const MAX_LINES_PER_FILE: usize = 1_500;
/// Untracked files larger than this are listed without content.
const MAX_UNTRACKED_BYTES: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
}

impl FileStatus {
    fn letter(self) -> &'static str {
        match self {
            FileStatus::Modified => "M",
            FileStatus::Added => "A",
            FileStatus::Deleted => "D",
            FileStatus::Renamed => "R",
            FileStatus::Untracked => "U",
        }
    }

    fn description(self) -> &'static str {
        match self {
            FileStatus::Modified => "Modified",
            FileStatus::Added => "Added",
            FileStatus::Deleted => "Deleted",
            FileStatus::Renamed => "Renamed",
            FileStatus::Untracked => "Untracked",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Hunk,
    Context,
    Added,
    Removed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub binary: bool,
    pub additions: usize,
    pub deletions: usize,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Debug)]
pub struct Changes {
    pub root: PathBuf,
    pub files: Vec<FileDiff>,
}

pub fn parse_diff(output: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut in_hunk = false;
    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            in_hunk = false;
            let path = rest
                .split_once(" b/")
                .map(|(_, path)| path)
                .unwrap_or(rest)
                .to_string();
            files.push(FileDiff {
                path,
                old_path: None,
                status: FileStatus::Modified,
                binary: false,
                additions: 0,
                deletions: 0,
                lines: Vec::new(),
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            continue;
        };
        if line.starts_with("@@") {
            in_hunk = true;
            file.lines.push(DiffLine {
                kind: LineKind::Hunk,
                text: line.to_string(),
            });
            continue;
        }
        if !in_hunk {
            if line.starts_with("new file mode") {
                file.status = FileStatus::Added;
            } else if line.starts_with("deleted file mode") {
                file.status = FileStatus::Deleted;
            } else if let Some(from) = line.strip_prefix("rename from ") {
                file.status = FileStatus::Renamed;
                file.old_path = Some(from.to_string());
            } else if let Some(to) = line.strip_prefix("rename to ") {
                file.path = to.to_string();
            } else if line.starts_with("Binary files ") {
                file.binary = true;
            } else if let Some(path) = line.strip_prefix("+++ b/") {
                file.path = path.to_string();
            }
            continue;
        }
        let (kind, text) = match line.as_bytes().first() {
            Some(b'+') => (LineKind::Added, &line[1..]),
            Some(b'-') => (LineKind::Removed, &line[1..]),
            Some(b' ') => (LineKind::Context, &line[1..]),
            // "\ No newline at end of file" and anything unexpected.
            _ => continue,
        };
        match kind {
            LineKind::Added => file.additions += 1,
            LineKind::Removed => file.deletions += 1,
            _ => {}
        }
        file.lines.push(DiffLine {
            kind,
            text: text.to_string(),
        });
    }
    files
}

/// Syntax colors for each diff line, as ranges within the line's text. The
/// Syntax colors for each diff line, as ranges within the line's text. The
/// new side (context and added lines) and the old side (context and removed
/// lines) are highlighted as two continuous texts, so strings and comments
/// that span lines keep their colors. Hunk headers stay plain.
pub fn line_highlights(
    path: &str,
    lines: &[DiffLine],
    texts: &[String],
    colors: &SyntaxColors,
) -> Vec<Vec<(Range<usize>, Rgb)>> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let language = name
        .rsplit_once('.')
        .map_or(name, |(_, extension)| extension);
    let mut new_side = String::new();
    let mut old_side = String::new();
    // For each line: which side it is read from, and where it starts there.
    let mut places = Vec::with_capacity(lines.len());
    for (line, text) in lines.iter().zip(texts) {
        let place = match line.kind {
            LineKind::Hunk => None,
            LineKind::Context => {
                old_side.push_str(text);
                old_side.push('\n');
                Some((true, push_line(&mut new_side, text)))
            }
            LineKind::Added => Some((true, push_line(&mut new_side, text))),
            LineKind::Removed => Some((false, push_line(&mut old_side, text))),
        };
        places.push(place);
    }
    let new_spans = crate::highlight::highlight(&new_side, Some(language), colors);
    let old_spans = crate::highlight::highlight(&old_side, Some(language), colors);
    places
        .into_iter()
        .zip(texts)
        .map(|(place, text)| {
            let Some((new, start)) = place else {
                return Vec::new();
            };
            let Some(spans) = (if new { &new_spans } else { &old_spans }) else {
                return Vec::new();
            };
            let end = start + text.len();
            let first = spans.partition_point(|(range, _)| range.end <= start);
            spans[first..]
                .iter()
                .take_while(|(range, _)| range.start < end)
                .map(|(range, color)| {
                    (
                        range.start.max(start) - start..range.end.min(end) - start,
                        *color,
                    )
                })
                .filter(|(range, _)| !range.is_empty())
                .collect()
        })
        .collect()
}

/// Appends `text` as a line and returns where it starts.
fn push_line(side: &mut String, text: &str) -> usize {
    let start = side.len();
    side.push_str(text);
    side.push('\n');
    start
}

/// Runs `git diff` in `workspace` and parses what it prints. Untracked files
/// are added from `git status`, with their content read from disk.
pub fn changes(workspace: &std::path::Path) -> Result<Vec<FileDiff>, String> {
    let run = |args: &[&str]| -> Result<String, String> {
        let output = std::process::Command::new("git")
            .args(args)
            .current_dir(workspace)
            .output()
            .map_err(|error| error.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).into_owned());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    // `--no-color` and a fixed prefix, so the parse does not depend on config.
    let tracked = run(&[
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "HEAD",
    ])?;
    let mut files = parse_diff(&tracked);
    // Untracked files are not in `git diff`; list them and read each one.
    if let Ok(status) = run(&["status", "--porcelain", "--untracked-files=all"]) {
        for line in status.lines() {
            let Some(path) = line.strip_prefix("?? ") else {
                continue;
            };
            let path = path.trim();
            let full = workspace.join(path);
            let Ok(meta) = std::fs::metadata(&full) else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            let binary = meta.len() > MAX_UNTRACKED_BYTES;
            let text = if binary {
                String::new()
            } else {
                std::fs::read_to_string(&full).unwrap_or_default()
            };
            let lines: Vec<DiffLine> = text
                .lines()
                .map(|line| DiffLine {
                    kind: LineKind::Added,
                    text: line.to_string(),
                })
                .collect();
            files.push(FileDiff {
                path: path.to_string(),
                old_path: None,
                status: FileStatus::Untracked,
                binary,
                additions: lines.len(),
                deletions: 0,
                lines,
            });
        }
    }
    Ok(files)
}

/// The workspace's files, one level deep, for the Files panel: the names and
/// whether each is a folder. Hidden entries and `.git` are left out.
pub fn list_directory(directory: &std::path::Path) -> Vec<(String, bool)> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut rows: Vec<(String, bool)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                return None;
            }
            let is_dir = entry.file_type().ok()?.is_dir();
            Some((name, is_dir))
        })
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    rows
}
