//! Reading and writing an agent's own config file for the formats that lay it out their own way.

use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result};

use crate::trust::replace;

/// The file's text; empty when it isn't there.
pub(super) fn read(file: &Path) -> Result<String> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(err).with_context(|| format!("cannot read {}", file.display())),
    }
}

/// Writes `text` over `file` read as `before` (see [`replace`]), when it changed. The first time, the file as it
/// was is kept beside it (`<name>.duolo-backup`), as [`super::install_json`] does.
pub(super) fn write(file: &Path, before: &str, text: &str) -> Result<()> {
    if text == before {
        return Ok(());
    }
    let mut name = file.file_name().context("config file has no name")?.to_owned();
    name.push(".duolo-backup");
    let kept = file.with_file_name(name);
    if !before.is_empty() && !kept.try_exists()? {
        // Configs may contain credentials. Publish a private, complete copy without overwriting another writer's.
        let mut backup = tempfile::NamedTempFile::new_in(file.parent().context("config file has no parent")?)?;
        backup.write_all(before.as_bytes())?;
        if let Err(err) = backup.persist_noclobber(&kept) {
            if err.error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(err.error.into());
            }
        }
    }
    write_own(file, before, text)
}

/// As [`write`], for a file that is Duolo's alone: nothing kept.
pub(super) fn write_own(file: &Path, before: &str, text: &str) -> Result<()> {
    if text == before {
        return Ok(());
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    replace(file, before, text)
}

/// `text` parsed as a JSON object (an empty file is an empty object). A UTF-8 byte order mark is skipped; comments
/// are not JSON, so a file with them is left alone.
pub(super) fn json_object(file: &Path, text: &str) -> Result<serde_json::Map<String, serde_json::Value>> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(serde_json::Map::new());
    }
    match serde_json::from_str(text).with_context(|| format!("{} is not JSON", file.display()))? {
        serde_json::Value::Object(map) => Ok(map),
        _ => anyhow::bail!("{} is not a JSON object", file.display()),
    }
}

/// `script` as one argument of `sh -c`, for an agent that splits its hook command into arguments itself
/// instead of handing it to a shell.
pub(super) fn sh_c(script: &str) -> String {
    format!("sh -c '{}'", script.replace('\'', r"'\''"))
}
