//! Merging Duolo's hooks into an agent's own config file kept as text (TOML, YAML): the edit works on the text so
//! the user's layout and comments stay as they are.

use std::path::Path;

use anyhow::Result;

use crate::trust::retrying;

/// Rewrites `file` to what `edit` makes of its text (empty when missing): written only when that differs, the
/// file as it was kept beside it the first time. An edit that fails leaves the file alone.
pub(super) fn rewrite(file: &Path, edit: impl Fn(&str) -> Result<String>) -> Result<()> {
    retrying(|| {
        let before = super::edit::read(file)?;
        let text = edit(&before)?;
        super::edit::write(file, &before, &text)
    })
}

/// `text` split into lines, each with its line ending.
pub(super) fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// `text` with a line break at its end, unless empty.
pub(super) fn ended(text: &str) -> String {
    let mut text = text.to_string();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// How far a line is indented (spaces).
pub(super) fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// A line with nothing but a comment, or nothing at all.
pub(super) fn is_blank(line: &str, comment: char) -> bool {
    let line = line.trim();
    line.is_empty() || line.starts_with(comment)
}
