//! Hooks files whose events list their commands directly (`{"version": 1, "hooks": {"<event>": [{"command": …}]}}`),
//! without Claude Code's groups: Cursor's and GitHub Copilot's.

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{json, Value};

use super::{is_ours, Placed};
use crate::trust::retrying;

/// A whole settings file: the hooks with the `version` these files must have.
pub(crate) fn settings(hooks: serde_json::Map<String, Value>) -> String {
    json!({ "version": 1, "hooks": hooks }).to_string()
}

/// Merges Duolo's hooks (by event, a list holding its one entry) into a hooks file whose entries keep their
/// command in one of `keys`, as [`super::install_json`] does for Claude Code's layout: an event that has Duolo's
/// entry keeps its place and is written over, a missing one goes last, the user's entries are left as they are,
/// a file that can't be read as JSON is left alone, and the file as it was is kept beside it the first time.
/// `version` is set to 1 only when the file has none.
pub(crate) fn install(file: &Path, hooks: &serde_json::Map<String, Value>, keys: &[&str]) -> Result<Vec<Placed>> {
    retrying(|| {
        let before = match std::fs::read_to_string(file) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err).with_context(|| format!("cannot read {}", file.display())),
        };
        let mut config: Value = if before.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(&before).with_context(|| format!("{} is not JSON", file.display()))?
        };
        let root = config.as_object_mut().context("hooks file is not an object")?;
        root.entry("version").or_insert(json!(1));
        let all = root.entry("hooks").or_insert_with(|| json!({}));
        let all = all.as_object_mut().context("hooks is not an object")?;
        let mut placed = Vec::new();
        for (event, entries) in hooks {
            let Some(mine) = entries.get(0) else { continue };
            let list = all.entry(event.clone()).or_insert_with(|| json!([]));
            let list = list.as_array_mut().context("hook event is not a list")?;
            let at = list.iter().position(|e| keys.iter().any(|k| e[*k].as_str().is_some_and(is_ours)));
            let group = match at {
                Some(at) => {
                    list[at] = mine.clone();
                    at
                }
                None => {
                    list.push(mine.clone());
                    list.len() - 1
                }
            };
            placed.push(Placed { event: event.clone(), group, handler: 0, entry: mine.clone() });
        }
        let text = serde_json::to_string_pretty(&config)? + "\n";
        super::edit::write(file, &before, &text)?;
        Ok(placed)
    })
}

#[cfg(test)]
mod tests {
    use super::super::MARK;
    use super::*;

    #[test]
    fn entries_merge_keeping_the_users_and_their_version() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hooks.json");
        let user =
            json!({"version": 2, "hooks": {"stop": [{"command": "audit.sh"}], "sessionStart": [{"command": "a.sh"}]}});
        std::fs::write(&file, user.to_string()).unwrap();
        let mine = |c: &str| {
            let mut m = serde_json::Map::new();
            m.insert("sessionStart".into(), json!([{"command": format!("{MARK} {c}"), "timeout": 10}]));
            m
        };
        let placed = install(&file, &mine("old"), &["command"]).unwrap();
        assert_eq!((placed[0].event.as_str(), placed[0].group), ("sessionStart", 1));
        assert_eq!(install(&file, &mine("new"), &["command"]).unwrap()[0].group, 1, "written over in place");
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(config["version"], 2, "the user's version is kept");
        assert_eq!(config["hooks"]["stop"], user["hooks"]["stop"]);
        let start = config["hooks"]["sessionStart"].as_array().unwrap();
        assert_eq!((start.len(), start[0]["command"].as_str()), (2, Some("a.sh")));
        assert_eq!(start[1]["command"], format!("{MARK} new"));
        let kept = std::fs::read_to_string(dir.path().join("hooks.json.duolo-backup")).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&kept).unwrap(), user);

        let fresh = dir.path().join("new/hooks.json");
        install(&fresh, &mine("x"), &["command"]).unwrap();
        let config: Value = serde_json::from_str(&std::fs::read_to_string(&fresh).unwrap()).unwrap();
        assert_eq!(config["version"], 1);

        std::fs::write(&file, "{ not json").unwrap();
        assert!(install(&file, &mine("x"), &["command"]).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json", "left alone");
    }
}
