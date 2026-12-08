//! The workspace's files and what git says about them: the tree the Files
//! panel draws, with each changed file's status and line counts.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::diff::FileStatus;

/// Names the tree never shows.
const SKIPPED_NAMES: [&str; 2] = [".git", ".DS_Store"];

/// One entry of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

#[derive(Default)]
pub struct GitState {
    pub status: HashMap<PathBuf, FileStatus>,
    /// Untracked folders git reports as a whole (`?? dir/`).
    pub untracked_dirs: Vec<PathBuf>,
    pub ignored: Vec<PathBuf>,
    /// Folders holding a changed file, colored like the change.
    pub changed_dirs: HashMap<PathBuf, FileStatus>,
    /// Lines added and removed per changed text file.
    pub line_changes: HashMap<PathBuf, (usize, usize)>,
}


impl GitState {
    pub fn status(&self, path: &Path) -> Option<FileStatus> {
        if let Some(status) = self.status.get(path) {
            return Some(*status);
        }
        if let Some(status) = self.changed_dirs.get(path) {
            return Some(*status);
        }
        self.untracked_dirs
            .iter()
            .any(|dir| path.starts_with(dir))
            .then_some(FileStatus::Untracked)
    }

    pub fn is_ignored(&self, path: &Path) -> bool {
        self.ignored.iter().any(|ignored| path.starts_with(ignored))
    }
}


pub fn read_directory(directory: &Path) -> Result<Vec<Entry>, String> {
    let mut entries: Vec<Entry> = fs::read_dir(directory)
        .map_err(|error| error.to_string())?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if SKIPPED_NAMES.contains(&name.as_str()) {
                return None;
            }
            let path = entry.path();
            // Follows symlinks, so a linked folder can be opened.
            let is_dir = fs::metadata(&path).is_ok_and(|metadata| metadata.is_dir());
            Some(Entry {
                name,
                path,
                is_dir,
            })
        })
        .collect();
    entries.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });
    Ok(entries)
}


/// Empty outside a git work tree or when git is missing.
pub fn git_state(workspace: &Path) -> GitState {
    let run = |arguments: &[&str]| -> Option<Vec<u8>> {
        let output = Command::new("git")
            .arg("-C")
            .arg(workspace)
            .args(arguments)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        output.status.success().then_some(output.stdout)
    };
    let Some(root) = run(&["rev-parse", "--show-toplevel"]) else {
        return GitState::default();
    };
    let root = PathBuf::from(String::from_utf8_lossy(&root).trim_end_matches(['\n', '\r']));
    let Some(status) = run(&["status", "--porcelain=v1", "-z", "--ignored"]) else {
        return GitState::default();
    };
    let mut state = parse_status(&String::from_utf8_lossy(&status), &root);
    if let Some(numstat) = run(&["diff", "HEAD", "--numstat", "-z", "--no-renames"]) {
        state.line_changes = parse_numstat(&String::from_utf8_lossy(&numstat), &root);
    }
    for (path, status) in &state.status {
        if *status == FileStatus::Untracked
            && let Some(lines) = count_lines(path)
        {
            state.line_changes.insert(path.clone(), (lines, 0));
        }
    }
    state
}


/// `git diff --numstat -z` lines: `added\tdeleted\tpath\0`. Binary files
/// report `-` and are skipped.
pub fn parse_numstat(output: &str, root: &Path) -> HashMap<PathBuf, (usize, usize)> {
    output
        .split('\0')
        .filter_map(|record| {
            let mut fields = record.splitn(3, '\t');
            let additions = fields.next()?.trim().parse().ok()?;
            let deletions = fields.next()?.parse().ok()?;
            let path = fields.next().filter(|path| !path.is_empty())?;
            Some((root.join(path), (additions, deletions)))
        })
        .filter(|(_, (additions, deletions))| additions + deletions > 0)
        .collect()
}


/// Line count of a small untracked text file, all of it new.
pub fn count_lines(path: &Path) -> Option<usize> {
    const MAX_BYTES: u64 = 1024 * 1024;
    if fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() || bytes.contains(&0) {
        return None;
    }
    let newlines = bytes.iter().filter(|&&byte| byte == b'\n').count();
    Some(newlines + usize::from(!bytes.ends_with(b"\n")))
}


pub fn parse_status(output: &str, root: &Path) -> GitState {
    let mut state = GitState::default();
    let mut tokens = output.split('\0').filter(|token| !token.is_empty());
    while let Some(token) = tokens.next() {
        if token.len() < 4 {
            continue;
        }
        let (code, path) = token.split_at(3);
        let code = code.trim_end();
        let is_dir = path.ends_with('/');
        let path = root.join(path.trim_end_matches('/'));
        let status = match code {
            "!!" => {
                state.ignored.push(path);
                continue;
            }
            "??" => FileStatus::Untracked,
            _ if code.contains('R') || code.contains('C') => {
                // The original path follows as its own token.
                tokens.next();
                FileStatus::Renamed
            }
            _ if code.contains('A') => FileStatus::Added,
            _ if code.contains('D') => FileStatus::Deleted,
            _ => FileStatus::Modified,
        };
        if is_dir {
            state.untracked_dirs.push(path.clone());
        } else {
            state.status.insert(path.clone(), status);
        }
        let mut parent = path.parent();
        while let Some(directory) = parent {
            if directory == root || !directory.starts_with(root) {
                break;
            }
            let entry = state
                .changed_dirs
                .entry(directory.to_path_buf())
                .or_insert(status);
            // A modification outweighs additions in the folder's color.
            if status == FileStatus::Modified {
                *entry = FileStatus::Modified;
            }
            parent = directory.parent();
        }
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> PathBuf {
        PathBuf::from("/work")
    }

    #[test]
    fn a_modified_file_marks_itself_and_its_folders() {
        let state = parse_status(" M src/main.rs\0", &root());
        assert_eq!(
            state.status(&root().join("src/main.rs")),
            Some(FileStatus::Modified)
        );
        assert_eq!(
            state.status(&root().join("src")),
            Some(FileStatus::Modified)
        );
        assert_eq!(state.status(&root()), None);
    }

    #[test]
    fn a_status_letter_picks_the_kind() {
        let state = parse_status(
            "A  added.rs\0 D gone.rs\0?? loose.rs\0R  new.rs\0old.rs\0",
            &root(),
        );
        assert_eq!(
            state.status(&root().join("added.rs")),
            Some(FileStatus::Added)
        );
        assert_eq!(
            state.status(&root().join("gone.rs")),
            Some(FileStatus::Deleted)
        );
        assert_eq!(
            state.status(&root().join("loose.rs")),
            Some(FileStatus::Untracked)
        );
        assert_eq!(
            state.status(&root().join("new.rs")),
            Some(FileStatus::Renamed)
        );
        // The rename's source is consumed, not marked.
        assert_eq!(state.status(&root().join("old.rs")), None);
    }

    #[test]
    fn an_untracked_folder_marks_what_is_inside_it() {
        let state = parse_status("?? newdir/\0", &root());
        assert_eq!(
            state.status(&root().join("newdir/deep/file.rs")),
            Some(FileStatus::Untracked)
        );
        assert_eq!(state.status(&root().join("elsewhere.rs")), None);
    }

    #[test]
    fn an_ignored_folder_is_not_a_change() {
        let state = parse_status("!! target/\0", &root());
        assert!(state.is_ignored(&root().join("target/debug")));
        assert_eq!(state.status(&root().join("target/debug")), None);
    }

    #[test]
    fn numstat_keeps_text_files_with_changes() {
        let changes = parse_numstat("3\t1\tsrc/main.rs\0-\t-\tlogo.png\0", &root());
        assert_eq!(changes.get(&root().join("src/main.rs")), Some(&(3, 1)));
        assert!(!changes.contains_key(&root().join("logo.png")));
    }
}
